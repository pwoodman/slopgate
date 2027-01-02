//! Advisory, file-local checks. Never authorize a release or delete a symbol.
pub(crate) mod quality;
use crate::{
    error::{Result, SgError},
    parse, util,
};
use regex::Regex;
use serde_json::{json, Value};
use std::{collections::HashMap, path::Path, sync::LazyLock};

struct Check {
    id: &'static str,
    pattern: Regex,
    advice: &'static str,
}

static CHECKS: LazyLock<Vec<Check>> = LazyLock::new(|| {
    [
("tenant_input",r"(?i)\breq(?:uest)?\.(?:body|params|query|headers|args|json|data)\b.{0,55}\b(?:x-)?(?:tenant|org)[_-]?id\b","Verify membership against the authenticated identity before selecting a tenant. Test a foreign tenant ID."),
("tls",r"\b(?:rejectUnauthorized|verify|verify_ssl)\s*[:=]\s*(?:false|False)\b","Check certificate verification. Test rejection of an untrusted server certificate."),
("tenant_cache",r"(?i)\b(?:cache|redis)\.(?:get|set|delete)\s*\(","Scope keys by verified tenant. Warm A's cache then read the same resource ID as B."),
("tenant_job",r"(?i)\b(?:enqueue|delay|queue\.add|apply_async)\s*\(","Carry verified tenant context into the worker. Alternate A/B retries on one worker and check isolation."),
("api_object",r"\.(?:findById|findUnique|get_object_or_404|getById)\s*\(","Test a second user's object ID on read and write. Verify denial leaves data unchanged."),
("api_payload",r"\.(?:create|update|assign|save)\s*\(\s*(?:req|request)\.(?:body|data|json)\b","Allowlist writable fields. Submit role and owner overrides and verify stored values stay protected."),
("api_response",r"\b(?:await\s+|return\s+)fetch\s*\(","Test 4xx/5xx and cancellation separately from transport errors. Check response status before accepting data."),
("unity_lookup",r"\b(?:GameObject\.Find(?:WithTag)?|FindObjectOfType|FindFirstObjectByType)\s*[<(]","Check for repeated scene searches in frame callbacks. Cache references and test scene reload."),
("unity_physics",r"\b\w+\.(?:AddForce|AddTorque|AddRelativeForce|AddForceAtPosition|MovePosition|MoveRotation)\s*\(","Apply physics changes in FixedUpdate. Test motion at two render rates."),
("unity_reference",r"\bGetComponent(?:InChildren|InParent)?\s*<","Check for missing components. Validate at startup or require the component on the prefab."),
("unity_event",r"\b(?:\w+(?:\.\w+)+\s*\+=\s*\w+(?:\.\w+)*|\w+(?:\.\w+)*\.AddListener\s*\(\s*\w+(?:\.\w+)*\s*\))","Pair event subscriptions with teardown. Disable and re-enable twice and assert one callback."),
("godot_physics",r"\bmove_and_(?:slide|collide)\s*\(","Check physics movement runs in _physics_process. Compare travel at two render frame rates."),
("godot_node",r"\b(?:instantiate|add_child)\s*\(","Check node ownership and cleanup. Repeat scene transitions and compare orphan counts."),
("three_resource",r"\bnew\s+(?:THREE\.)?\w*(?:Geometry|Material|Texture|WebGLRenderer)\s*\(","Dispose owned GPU resources on teardown, preserve shared assets. Compare renderer.info.memory across remounts."),
("godot_reference",r"\bget_node\s*\(","Validate the scene path on reload. For optional nodes use get_node_or_null and handle absence."),
("react_effect",r"\b(?:window|document)\.addEventListener\s*\(","Return a cleanup function from the effect. Match the event and callback across remounts."),
("fastapi_blocking",r"\b(?:requests\.(?:get|post|put|delete)|time\.sleep)\s*\(","Avoid blocking the event loop in an async route. Use an async client or offload blocking work."),
("three_loop",r"\b(?:requestAnimationFrame|setAnimationLoop)\s*\(","Stop the render loop on teardown. Remount twice and check only one loop remains."),
].into_iter().filter_map(|(id,p,advice)|Some(Check{id,pattern:Regex::new(p).ok()?,advice})).collect()
});

fn language(path: &Path) -> &'static str {
    if path.extension().is_some_and(|x| x == "tsx") {
        "tsx"
    } else {
        parse::language_of(path).unwrap_or("")
    }
}

fn parse_review(lang: &str, source: &str) -> Option<tree_sitter::Tree> {
    if !matches!(
        lang,
        "python"
            | "javascript"
            | "typescript"
            | "tsx"
            | "csharp"
            | "gdscript"
            | "java"
            | "go"
            | "ruby"
            | "php"
            | "kotlin"
            | "rust"
    ) {
        return None;
    }
    crate::grammar::parse_bounded(lang, source, std::time::Instant::now())
}

// A named limit may itself be public. Suggest a boundary case without failing the gate.
pub(crate) const CONSTANT_ADVICE: &str =
    "Check what depends on this value. For a limit, exercise inputs at and just beyond it.";

fn constant_assertion(code: &str) -> Option<usize> {
    static PATTERN: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r"(?x) ^\s* (?:
                assert\s+ [A-Z][A-Z0-9_]+ \s*==\s* [0-9]+
              | (?:self\.assertEqual|assert_eq!) \s*\(\s* [A-Z][A-Z0-9_]+ \s*,\s* [0-9]+ \s*\)
              | expect\s*\(\s* [A-Z][A-Z0-9_]+ \s*\)\.to(?:Be|Equal)\s*\(\s* [0-9]+ \s*\)
            ) \s*;?\s*$",
        )
        .ok()
    });
    let pattern = PATTERN.as_ref()?;
    code.lines()
        .position(|line| pattern.is_match(line))
        .map(|line| line + 1)
}

fn ancestor<'a>(n: tree_sitter::Node<'a>, kinds: &[&str]) -> Option<tree_sitter::Node<'a>> {
    std::iter::successors(Some(n), |n| n.parent()).find(|p| kinds.contains(&p.kind()))
}

// Keep byte offsets stable for tree lookups and line numbers.
fn code_only(tree: &tree_sitter::Tree, source: &str) -> String {
    let mut bytes = source.as_bytes().to_vec();
    let mut cursor = tree.walk();
    loop {
        let n = cursor.node();
        if n.kind().contains("comment")
            || matches!(
                n.kind(),
                "string"
                    | "string_literal"
                    | "verbatim_string_literal"
                    | "template_string"
                    | "interpolated_string_expression"
                    | "raw_string_literal"
                    | "character_literal"
                    | "regex"
                    | "jsx_text"
            )
        {
            // Preserve only literal request keys in indexed access, never prose or comments.
            let header_key = matches!(n.kind(), "string" | "string_literal")
                && n.parent().is_some_and(|p| {
                    matches!(
                        p.kind(),
                        "subscript" | "subscript_expression" | "element_access_expression"
                    )
                })
                && matches!(
                    source[n.byte_range()]
                        .trim_matches(['\'', '"'])
                        .to_ascii_lowercase()
                        .as_str(),
                    "x-tenant-id"
                        | "tenant-id"
                        | "tenant_id"
                        | "tenantid"
                        | "orgid"
                        | "org_id"
                        | "x-org-id"
                );
            if !header_key {
                for b in &mut bytes[n.byte_range()] {
                    if *b != b'\n' {
                        *b = b' ';
                    }
                }
            }
        } else if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return String::from_utf8(bytes).expect("masked syntax spans");
            }
        }
    }
}

fn unity_asset(path: &Path, source: &str) -> Option<Vec<Value>> {
    if !matches!(path.extension()?.to_str()?, "unity" | "prefab" | "asset") {
        return None;
    }
    static EMPTY: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r"^  m_Script:\s*\{\s*fileID:\s*(?:0|[0-9]+,\s*guid:\s*0{32},\s*type:\s*3)\s*\}\s*$",
        )
        .ok()
    });
    let empty_pattern = EMPTY.as_ref()?;
    let mut component = false;
    let mut hits = vec![];
    for (i, line) in source.lines().enumerate() {
        if line.starts_with("--- ") {
            component = line.starts_with("--- !u!114 ");
        }
        if component && empty_pattern.is_match(line) {
            hits.push(json!({"check":"unity_missing_script","line":i+1,"review":"Null MonoBehaviour script reference. Inspect the component and restore its script in Unity."}));
            if hits.len() == 6 {
                break;
            }
        }
    }
    Some(hits)
}

fn paired_event(class: tree_sitter::Node<'_>, code: &str, event: &str, teardown: &str) -> bool {
    let pair = event
        .replace("+=", "-=")
        .replace(".AddListener", ".RemoveListener")
        .split_whitespace()
        .collect::<String>();
    let Some(body) = class.child_by_field_name("body") else {
        return false;
    };
    let mut c = body.walk();
    for method in body.named_children(&mut c) {
        if method.kind() != "method_declaration"
            || !method
                .child_by_field_name("name")
                .is_some_and(|n| &code[n.byte_range()] == teardown)
        {
            continue;
        }
        let Some(block) = method.child_by_field_name("body") else {
            continue;
        };
        let mut statements = block.walk();
        for statement in block.named_children(&mut statements) {
            let Some(expr) = statement.named_child(0) else {
                continue;
            };
            if matches!(
                expr.kind(),
                "assignment_expression" | "invocation_expression"
            ) && code[expr.byte_range()]
                .split_whitespace()
                .collect::<String>()
                == pair
            {
                return true;
            }
        }
        if block.kind() == "arrow_expression_clause"
            && block.named_child(0).is_some_and(|expr| {
                code[expr.byte_range()]
                    .split_whitespace()
                    .collect::<String>()
                    == pair
            })
        {
            return true;
        }
    }
    false
}

fn lifecycle(lang: &str, source: &str, tree: &tree_sitter::Tree) -> Result<Value> {
    if !matches!(
        lang,
        "javascript" | "typescript" | "tsx" | "gdscript" | "csharp"
    ) {
        return Err(SgError::unverified(
            "lifecycle",
            "Choose a C#, GDScript, JS, TS, TSX or Unity text asset.",
        ));
    }
    if tree.root_node().has_error() {
        return Err(SgError::unverified(
            "syntax",
            "Incomplete parse. Check syntax first.",
        ));
    }
    let code = code_only(tree, source);
    let mut hits = review_code(lang, source, tree, &code);
    hits.retain(|v| {
        matches!(
            v["check"].as_str(),
            Some(
                "unity_lookup"
                    | "unity_reference"
                    | "unity_physics"
                    | "godot_physics"
                    | "godot_reference"
                    | "godot_node"
            )
        )
    });
    let mut emit = |id: &str, line: usize, tip: &str| {
        if hits.len() < 16 {
            hits.push(json!({"check":id,"line":line,"review":tip}));
        }
    };
    if lang == "csharp" {
        let rule = CHECKS
            .iter()
            .find(|r| r.id == "unity_event")
            .ok_or_else(|| SgError::internal("rule", "Unity rule unavailable"))?;
        for m in rule.pattern.find_iter(&code).take(128) {
            let Some(n) = tree
                .root_node()
                .descendant_for_byte_range(m.start(), m.start() + 1)
            else {
                continue;
            };
            let Some(class) = ancestor(n, &["class_declaration"]) else {
                continue;
            };
            let Some(method) = ancestor(n, &["method_declaration"]) else {
                continue;
            };
            let Some(body) = class.child_by_field_name("body") else {
                continue;
            };
            if !code[class.start_byte()..body.start_byte()].contains("MonoBehaviour") {
                continue;
            }
            let name = method
                .child_by_field_name("name")
                .map(|v| &code[v.byte_range()])
                .unwrap_or("");
            let teardown = match name {
                "OnEnable" => "OnDisable",
                "Awake" | "Start" => "OnDestroy",
                _ => continue,
            };
            if !paired_event(class, &code, m.as_str(), teardown) {
                emit(
                    rule.id,
                    n.start_position().row + 1,
                    &format!(
                        "Match this receiver, event and callback in {teardown}. Test re-enable and scene reload."
                    ),
                );
            }
        }
    } else if lang == "gdscript" {
        static SIGNAL: LazyLock<Option<Regex>> =
            LazyLock::new(|| Regex::new(r"\b([\w.]+)\.connect\s*\(\s*([\w.]+)\s*\)").ok());
        let signal_pattern = SIGNAL
            .as_ref()
            .ok_or_else(|| SgError::internal("pattern", "Invalid SIGNAL rule"))?;
        let mut exit = String::new();
        let mut c = tree.root_node().walk();
        for f in tree.root_node().named_children(&mut c) {
            if f.child_by_field_name("name")
                .is_some_and(|id| &code[id.byte_range()] == "_exit_tree")
            {
                exit = code[f.byte_range()].split_whitespace().collect();
            }
        }
        for m in signal_pattern.captures_iter(&code).take(128) {
            let start = m.get(0).map_or(0, |v| v.start());
            let Some(n) = tree.root_node().descendant_for_byte_range(start, start + 1) else {
                continue;
            };
            let method =
                ancestor(n, &["function_definition"]).and_then(|v| v.child_by_field_name("name"));
            if method.is_some_and(|v| matches!(&code[v.byte_range()], "_ready" | "_enter_tree"))
                && !exit
                    .match_indices(&format!("{}.disconnect({})", &m[1], &m[2]))
                    .any(|(pos, _)| {
                        pos == 0
                            || !exit[..pos]
                                .ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '.'))
                    })
            {
                emit(
                    "godot_signal",
                    n.start_position().row + 1,
                    "Check matching disconnect in _exit_tree if the signal owner outlives this node.",
                );
            }
        }
    } else {
        let mut c = tree.root_node().walk();
        let three = code.contains("THREE.")
            || tree.root_node().named_children(&mut c).any(|n| {
                n.kind() == "import_statement"
                    && n.child_by_field_name("source")
                        .is_some_and(|v| matches!(&source[v.byte_range()], "'three'" | "\"three\""))
            });
        if three {
            static CREATE: LazyLock<Option<Regex>> = LazyLock::new(|| {
                Regex::new(r"\bnew\s+(?:THREE\.)?\w*(?:Geometry|Material|Texture|WebGLRenderer|RenderTarget|Controls|EffectComposer|PMREMGenerator|Skeleton|InstancedMesh)\s*\(").ok()
            });
            let create_pattern = CREATE
                .as_ref()
                .ok_or_else(|| SgError::internal("pattern", "Invalid CREATE rule"))?;
            static LOOP: LazyLock<Option<Regex>> = LazyLock::new(|| {
                Regex::new(r"\brequestAnimationFrame\s*\(|\b[\w.]+\.setAnimationLoop\s*\(").ok()
            });
            let loop_pattern = LOOP
                .as_ref()
                .ok_or_else(|| SgError::internal("pattern", "Invalid LOOP rule"))?;
            for (pattern, resource) in [(create_pattern, true), (loop_pattern, false)] {
                for m in pattern.find_iter(&code).take(128) {
                    let Some(n) = tree
                        .root_node()
                        .descendant_for_byte_range(m.start(), m.start() + 1)
                    else {
                        continue;
                    };
                    let scope =
                        ancestor(n, &["statement_block", "program"]).unwrap_or(tree.root_node());
                    let owner = ancestor(n, &["variable_declarator", "assignment_expression"])
                        .and_then(|v| {
                            v.child_by_field_name("name")
                                .or_else(|| v.child_by_field_name("left"))
                        });
                    let suffix = &code[m.end()..scope.end_byte()];
                    let cleanup = if m.as_str().contains(".setAnimationLoop") {
                        if suffix.trim_start().starts_with("null") {
                            continue;
                        }
                        Some(format!(
                            "{}.setAnimationLoop(null)",
                            m.as_str()
                                .split_once(".setAnimationLoop")
                                .map_or(m.as_str(), |v| v.0)
                        ))
                    } else {
                        owner.map(|id| {
                            if resource {
                                format!("{}.dispose()", &code[id.byte_range()])
                            } else {
                                format!("cancelAnimationFrame({})", &code[id.byte_range()])
                            }
                        })
                    };
                    let compact = suffix.split_whitespace().collect::<String>();
                    if cleanup.is_some_and(|pattern| {
                        compact.match_indices(&pattern).any(|(i, _)| {
                            i == 0
                                || !compact[..i].ends_with(|c: char| {
                                    c.is_alphanumeric() || matches!(c, '_' | '$' | '.')
                                })
                        })
                    }) {
                        continue;
                    }
                    if resource {
                        emit(
                            "three_resource",
                            n.start_position().row + 1,
                            "Check disposal of this owned object on teardown, including controls and render targets.",
                        )
                    } else {
                        emit(
                            "three_loop",
                            n.start_position().row + 1,
                            "Cancel the pending frame by ID or clear this renderer's animation loop on teardown.",
                        )
                    }
                }
            }
        }
    }
    hits.sort_by_key(|v| v["line"].as_u64());
    Ok(
        json!({"scope":"File-local lifecycle patterns, up to 16 prompts. Verify ownership and dynamic teardown in the engine.","items":hits,"total":hits.len()}),
    )
}

fn listener_key<'a>(
    call: tree_sitter::Node<'_>,
    source: &'a str,
    suffix: &str,
) -> Option<(&'a str, &'static str, &'a str, &'a str, &'a str)> {
    let receiver =
        source[call.child_by_field_name("function")?.byte_range()].strip_suffix(suffix)?;
    let args = call.child_by_field_name("arguments")?;
    let mut c = args.walk();
    let mut values = args
        .named_children(&mut c)
        .filter(|v| v.kind() != "comment");
    let event = values.next()?;
    let handler = values.next()?;
    if !matches!(handler.kind(), "identifier" | "member_expression") {
        return None;
    }
    let capture = values.next().map_or("false", |v| &source[v.byte_range()]);
    let raw = &source[event.byte_range()];
    let kind = if event.kind() == "string" {
        raw.trim_matches(['\'', '"'])
    } else {
        raw
    };
    Some((
        receiver,
        event.kind(),
        kind,
        &source[handler.byte_range()],
        capture,
    ))
}

fn missing_listener(n: tree_sitter::Node<'_>, source: &str) -> bool {
    let Some(add) = ancestor(n, &["call_expression"]) else {
        return false;
    };
    let Some(effect) = std::iter::successors(add.parent(), |v| v.parent()).find(|p| {
        p.kind() == "call_expression"
            && p.child_by_field_name("function").is_some_and(|f| {
                matches!(
                    &source[f.byte_range()],
                    "useEffect" | "React.useEffect" | "useLayoutEffect" | "React.useLayoutEffect"
                )
            })
    }) else {
        return false;
    };
    let Some(key) = listener_key(add, source, ".addEventListener") else {
        return true;
    };
    let mut cursor = effect.walk();
    loop {
        let call = cursor.node();
        if call.kind() == "call_expression"
            && call.start_byte() > add.end_byte()
            && listener_key(call, source, ".removeEventListener") == Some(key)
            && ancestor(call, &["arrow_function", "function_expression"]).is_some_and(|f| {
                f.parent().is_some_and(|r| {
                    r.kind() == "return_statement"
                        && r.start_byte() > add.end_byte()
                        && ancestor(r, &["arrow_function", "function_expression"])
                            == ancestor(add, &["arrow_function", "function_expression"])
                })
            })
        {
            return false;
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return true;
            }
        }
    }
}

fn review_tree(lang: &str, source: &str, tree: &tree_sitter::Tree) -> Vec<Value> {
    review_code(lang, source, tree, &code_only(tree, source))
}
fn review_code(lang: &str, source: &str, tree: &tree_sitter::Tree, code: &str) -> Vec<Value> {
    let js = matches!(lang, "javascript" | "typescript" | "tsx");
    let mut cursor = tree.root_node().walk();
    let three_import = js
        && tree.root_node().named_children(&mut cursor).any(|n| {
            n.kind() == "import_statement"
                && n.child_by_field_name("source")
                    .is_some_and(|v| matches!(&source[v.byte_range()], "'three'" | "\"three\""))
        });
    let tenant = code.to_ascii_lowercase().contains("tenant");
    let mut hits = vec![];
    for rule in CHECKS.iter() {
        let active = match rule.id {
            "tenant_cache" | "tenant_job" => tenant,
            id if id.starts_with("unity_") => {
                lang == "csharp" && (code.contains("MonoBehaviour") || code.contains("UnityEngine"))
            }
            id if id.starts_with("godot_") => lang == "gdscript",
            "three_resource" | "three_loop" => js && (code.contains("THREE.") || three_import),
            "react_effect" => {
                js && (code.contains("useEffect") || code.contains("useLayoutEffect"))
            }
            "fastapi_blocking" => lang == "python" && code.contains("FastAPI"),
            _ => true,
        };
        if !active {
            continue;
        }
        for m in rule.pattern.find_iter(code).take(128) {
            if code.as_bytes()[m.start()].is_ascii_whitespace() {
                continue;
            }
            let Some(n) = tree
                .root_node()
                .descendant_for_byte_range(m.start(), m.start() + 1)
            else {
                continue;
            };
            let method = ancestor(
                n,
                &[
                    "method_declaration",
                    "function_definition",
                    "function_definition_statement",
                    "local_function_statement",
                    "lambda_expression",
                    "anonymous_method_expression",
                ],
            );
            let name = method
                .and_then(|p| p.child_by_field_name("name"))
                .map(|v| &code[v.byte_range()])
                .unwrap_or("");
            if rule.id.starts_with("unity_")
                && code.contains("MonoBehaviour")
                && !ancestor(n, &["class_declaration"]).is_some_and(|class| {
                    class.child_by_field_name("body").is_some_and(|b| {
                        code[class.start_byte()..b.start_byte()].contains("MonoBehaviour")
                    })
                })
            {
                continue;
            }
            let relevant = match rule.id {
                "unity_lookup" => matches!(name, "Update" | "FixedUpdate" | "LateUpdate"),
                "unity_physics" => matches!(name, "Update" | "LateUpdate"),
                "unity_reference" => ancestor(n, &["member_access_expression"])
                    .is_some_and(|p| code[p.byte_range()].contains(">().")),
                "unity_event" => {
                    name == "OnEnable"
                        && ancestor(n, &["class_declaration"]).is_some_and(|class| {
                            !paired_event(class, code, m.as_str(), "OnDisable")
                        })
                }
                "godot_physics" => name == "_process",
                "fastapi_blocking" => {
                    method.is_some_and(|p| code[p.byte_range()].starts_with("async def "))
                }
                "react_effect" => missing_listener(n, source),
                "three_resource" => {
                    let var = ancestor(n, &["variable_declarator"])
                        .and_then(|p| p.child_by_field_name("name"));
                    !var.is_some_and(|v| {
                        let scope = ancestor(v, &["statement_block", "program"])
                            .unwrap_or(tree.root_node());
                        let label = &code[v.byte_range()];
                        code[scope.byte_range()]
                            .match_indices(&format!("{label}.dispose("))
                            .any(|(offset, _)| {
                                let start = scope.start_byte() + offset;
                                start > m.end()
                                    && tree
                                        .root_node()
                                        .descendant_for_byte_range(start, start + 1)
                                        .is_some_and(|id| {
                                            id.kind() == "identifier" && id.start_byte() == start
                                        })
                            })
                    })
                }
                _ => true,
            };
            if relevant {
                hits.push(
                    json!({"check":rule.id,"line":n.start_position().row+1,"review":rule.advice}),
                );
                break;
            }
        }
    }
    hits.sort_by_key(|h| h["line"].as_u64());
    hits
}

pub fn review(path: &str, source: &str) -> Vec<Value> {
    if let Some(hits) = unity_asset(Path::new(path), source) {
        return hits;
    }
    let lang = language(Path::new(path));
    // These are necessary literals, never evidence for a finding. Use the full
    // syntax path for probable matches, including comments between tokens.
    let marker = source.to_ascii_lowercase();
    if ![
        "req.",
        "request.",
        "verify",
        "rejectunauthorized",
        "tenant",
        "findbyid",
        "findunique",
        "get_object_or_404",
        "getbyid",
        "fetch",
        "monobehaviour",
        "unityengine",
        "three",
        "requestanimationframe",
        "setanimationloop",
        "useeffect",
        "uselayouteffect",
        "fastapi",
    ]
    .iter()
    .any(|key| marker.contains(key))
        && lang != "gdscript"
    {
        return Vec::new();
    }
    let Some(tree) = parse_review(lang, source) else {
        return Vec::new();
    };
    let mut hits = review_tree(lang, source, &tree);
    if matches!(
        lang,
        "gdscript" | "csharp" | "javascript" | "typescript" | "tsx"
    ) {
        if let Ok(report) = lifecycle(lang, source, &tree) {
            for hit in report["items"].as_array().into_iter().flatten() {
                if !hits
                    .iter()
                    .any(|h| h["check"] == hit["check"] && h["line"] == hit["line"])
                {
                    hits.push(hit.clone());
                }
            }
        }
    }
    hits
}

pub type ProbeCache =
    std::sync::Mutex<std::collections::VecDeque<((String, String, String), Value)>>;
pub fn probe(root: &Path, path: &str, limit: u64, kind: &str, cache: &ProbeCache) -> Result<Value> {
    if kind == "dependencies" && matches!(path, "" | "." | "./") {
        let mut choices = Vec::new();
        for candidate in [
            "package.json",
            "Cargo.toml",
            "requirements.txt",
            "Packages/manifest.json",
        ] {
            if util::resolve_inside(root, candidate)?.is_file() {
                choices.push(candidate)
            }
        }
        return match choices.as_slice() {
            [one] => {
                let mut result = probe(root, one, limit, kind, cache)?;
                result["manifest"] = json!(one);
                Ok(result)
            }
            [] => Err(SgError::unverified(
                "dependencies",
                "No supported root manifest. Specify a manifest path.",
            )),
            _ => Err(SgError::unverified(
                "dependencies",
                format!("Select a target from {}", choices.join(", ")),
            )),
        };
    }
    if path
        .replace('\\', "/")
        .split('/')
        .any(|p| matches!(p.to_ascii_lowercase().as_str(), ".git" | ".slopgate"))
    {
        return Err(SgError::fail("protected_path", "Choose a project file"));
    }
    let file = util::resolve_inside(root, path)?;
    if !file.is_file() {
        return Err(SgError::unverified("target", "Expected a regular file"));
    }
    let bytes = util::read_bytes_limited(&file, limit.min(2_097_152))?;
    let source = std::str::from_utf8(&bytes)
        .map_err(|_| SgError::unverified("encoding", "Expected UTF-8"))?;
    if kind == "dependencies" {
        return crate::dependencies::check(root, &file, source, limit);
    }
    let key = (kind.to_owned(), path.to_owned(), util::sha256_hex(&bytes));
    if let Some((_, result)) = cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(k, _)| *k == key)
    {
        return Ok(result.clone());
    }
    let result = if kind == "auto" {
        // Limit automatic checks to the languages supported by each analyzer.
        let selected = match language(&file) {
            "csharp" | "gdscript" => "lifecycle",
            "javascript" | "typescript" | "tsx"
                if source.contains("THREE.")
                    || source.contains("from 'three")
                    || source.contains("from \"three") =>
            {
                "lifecycle"
            }
            _ if matches!(
                file.extension().and_then(|x| x.to_str()),
                Some("unity" | "prefab" | "asset")
            ) =>
            {
                "lifecycle"
            }
            _ => "review",
        };
        let mut report = file_probe(Path::new(path), source, selected)?;
        report["check"] = json!(selected);
        report["evidence"] = json!("static");
        if report["total"] != 0 {
            report["target"] = json!(path);
        }
        report
    } else {
        file_probe(Path::new(path), source, kind)?
    };
    let mut entries = cache.lock().unwrap_or_else(|e| e.into_inner());
    if entries.len() >= 32 {
        entries.pop_front();
    }
    entries.push_back((key, result.clone()));
    Ok(result)
}
fn file_probe(file: &Path, source: &str, kind: &str) -> Result<Value> {
    if matches!(kind, "review" | "lifecycle") {
        if let Some(hits) = unity_asset(file, source) {
            return Ok(
                json!({"scope":"Unity text assets. First six null script references only.","total":hits.len(),"items":hits}),
            );
        }
    }
    let lang = language(file);
    let tree = parse_review(lang, source);
    match kind {
        "unused" => unused(lang, source, tree.as_ref()),
        _ => {
            let Some(parsed) = tree.as_ref() else {
                return Err(SgError::unverified(
                    "syntax",
                    "No supported parse. Check the file type and size.",
                ));
            };
            if kind == "lifecycle" {
                return lifecycle(lang, source, parsed);
            }
            let mut hits = review_tree(lang, source, parsed);
            let quality = if crate::engine::is_test_path(&file.to_string_lossy()) {
                quality::assess(file, source, Some(parsed))
            } else {
                None
            };
            if let Some(line) = quality.as_ref().and_then(|q| q.constant_line) {
                hits.push(
                    json!({"check":"constant_assertion","line":line,"review":CONSTANT_ADVICE}),
                );
                hits.sort_by_key(|h| h["line"].as_u64());
            }
            let count = hits.len();
            hits.truncate(6);
            let mut result =
                json!({"scope":"file-local review prompts only","total":count,"items":hits});
            if let Some(score) = quality {
                result["test_quality"] = json!(score);
            }
            if source.len() <= 262144 {
                match unused(lang, source, tree.as_ref()) {
                    Ok(mut report) => {
                        if report["total"] != 0 {
                            if let Some(items) = report["items"].as_array_mut() {
                                items.truncate(3);
                            }
                            result["unused_candidates"] = report;
                        }
                    }
                    Err(_) => result["unused_scan"] = json!("unavailable"),
                }
            } else {
                result["unused_scan"] = json!("large file, request unused separately")
            }
            Ok(result)
        }
    }
}

fn unused(lang: &str, source: &str, tree: Option<&tree_sitter::Tree>) -> Result<Value> {
    if !matches!(
        lang,
        "python" | "javascript" | "typescript" | "tsx" | "rust" | "csharp" | "gdscript"
    ) {
        return Err(SgError::unverified(
            "unsupported",
            "Use a native unused-symbol check for this language",
        ));
    }
    let tree = tree
        .filter(|t| !t.root_node().has_error())
        .ok_or_else(|| SgError::unverified("syntax", "Incomplete parse. Check syntax first."))?;
    let mut counts = HashMap::new();
    let mut candidates = Vec::new();
    let mut cursor = tree.walk();
    loop {
        let n = cursor.node();
        if matches!(
            n.kind(),
            "string" | "string_literal" | "interpreted_string_literal"
        ) && n.byte_range().len() <= 100
        {
            let key = source[n.byte_range()].trim_matches(['\'', '"']);
            if ancestor(
                n,
                &[
                    "call",
                    "call_expression",
                    "invocation_expression",
                    "subscript",
                    "subscript_expression",
                    "element_access_expression",
                    "assignment",
                    "assignment_expression",
                    "pair",
                ],
            )
            .is_some_and(|p| {
                let expr = &source[p.byte_range()];
                [
                    "__all__",
                    "getattr(",
                    "hasattr(",
                    "delattr(",
                    "methodcaller(",
                    "attrgetter(",
                    "vars(",
                    "__dict__",
                    "GetProperty(",
                    "InvokeMember(",
                    "GetEvent(",
                    "Object.defineProperty(",
                    "Object.hasOwn(",
                    "nameof(",
                    "load_method(",
                    "callv(",
                    "has_method(",
                    "register_callback(",
                    "add_callback(",
                    "add_done_callback(",
                    "set_callback(",
                    "setattr(",
                    "globals()",
                    "locals()",
                    "GetMethod(",
                    "GetField(",
                    "SendMessage(",
                    "Invoke(",
                    "Callable(",
                    "call(",
                    "connect(",
                    "CallDeferred(",
                    "call_deferred(",
                    "StartCoroutine(",
                    "exports",
                    "Reflect.",
                    "[\"",
                    "['",
                ]
                .iter()
                .any(|key| expr.contains(key))
            }) {
                *counts.entry(key).or_insert(0usize) += 1;
            }
        }
        if matches!(
            n.kind(),
            "identifier" | "shorthand_property_identifier" | "type_identifier"
        ) || lang == "gdscript" && n.kind() == "name"
        {
            let name = &source[n.byte_range()];
            *counts.entry(name).or_insert(0usize) += 1;
            if let Some(parent) = n.parent() {
                let container = parent.parent().map(|p| p.kind()).unwrap_or("");
                let named = |field: &str| parent.child_by_field_name(field) == Some(n);
                let kind = match parent.kind() {
                    "assignment"
                        if lang == "python"
                            && named("left")
                            && !name.starts_with('_')
                            && inside_function(parent) =>
                    {
                        Some("local")
                    }
                    "variable_declarator"
                        if named("name")
                            && (lang != "csharp"
                                || container == "variable_declaration"
                                    && inside_function(parent))
                            && parent
                                .parent()
                                .and_then(|x| x.parent())
                                .is_none_or(|p| p.kind() != "export_statement") =>
                    {
                        Some("binding")
                    }
                    "let_declaration" if named("pattern") && !name.starts_with('_') => {
                        Some("local")
                    }
                    "variable_statement"
                        if lang == "gdscript" && named("name") && inside_function(parent) =>
                    {
                        Some("local")
                    }
                    "function_definition"
                        if lang == "python"
                            && named("name")
                            && name.starts_with('_')
                            && !name.starts_with("__")
                            && container == "module" =>
                    {
                        Some("helper")
                    }
                    "function_declaration"
                        if named("name")
                            && matches!(lang, "typescript" | "javascript" | "tsx")
                            && container != "export_statement" =>
                    {
                        Some("helper")
                    }
                    "function_item"
                        if named("name")
                            && name != "main"
                            && container == "source_file"
                            && !source[parent.byte_range()].trim_start().starts_with("pub")
                            && parent
                                .prev_named_sibling()
                                .is_none_or(|p| p.kind() != "attribute_item") =>
                    {
                        Some("helper")
                    }
                    _ => None,
                };
                if let Some(k) = kind.filter(|_| name != "_" && name.len() <= 96) {
                    candidates.push((name, k, n.start_position().row + 1));
                }
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                candidates.retain(|(name, _, _)| counts.get(name) == Some(&1));
                let total = candidates.len();
                let items:Vec<_>=candidates.into_iter().take(8).map(|(name,kind,line)|json!({"name":util::redact(name),"kind":kind,"line":line})).collect();
                return Ok(
                    json!({"scope":"single identifier occurrence in file. Check external use, callbacks and side effects before removal.","total":total,"items":items}),
                );
            }
        }
    }
}

fn inside_function(mut n: tree_sitter::Node<'_>) -> bool {
    while let Some(p) = n.parent() {
        match p.kind() {
            "function_definition"
            | "method_declaration"
            | "function_definition_statement"
            | "constructor_declaration" => return true,
            "class_definition" | "class_declaration" => return false,
            _ => n = p,
        }
    }
    false
}

pub(crate) fn supported(path: &str) -> Vec<&'static str> {
    let file = Path::new(path);
    let lang = language(file);
    let mut probes = vec!["project"];
    if matches!(
        file.extension().and_then(|x| x.to_str()),
        Some("json" | "toml" | "jsonc")
    ) {
        probes.push("mcp_config");
    }
    if crate::grammar::supports(lang) {
        probes.push("syntax");
    }
    if matches!(
        lang,
        "python" | "javascript" | "typescript" | "tsx" | "java" | "go" | "rust"
    ) {
        probes.extend(["repair", "symbol", "health"]);
    }
    if matches!(
        lang,
        "python"
            | "javascript"
            | "typescript"
            | "tsx"
            | "java"
            | "go"
            | "rust"
            | "csharp"
            | "gdscript"
            | "ruby"
            | "php"
            | "kotlin"
    ) {
        probes.extend(["review", "auto"]);
    }
    if matches!(
        file.extension().and_then(|e| e.to_str()),
        Some("unity" | "prefab" | "asset")
    ) {
        probes.push("review");
        probes.push("lifecycle");
    }
    if matches!(
        lang,
        "javascript" | "typescript" | "tsx" | "csharp" | "gdscript"
    ) {
        probes.push("lifecycle");
    }
    probes
}
