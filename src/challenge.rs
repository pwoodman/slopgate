//! Exercise simple alternative implementations only in disposable project copies.
use crate::{engine::Engine, exec, index, replay, util, Result, SgError};
use serde_json::{json, Value};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use tree_sitter::Node;

fn unsupported() -> SgError {
    SgError::unverified("challenge_scope","Select a simple single-argument integer function in Python, JavaScript, TypeScript or Go and an approved matching suite.")
}

fn eval(n: Node<'_>, s: &str, param: &str, x: i64, depth: u8) -> Option<i64> {
    if depth > 24 {
        return None;
    }
    let child = |node| eval(node, s, param, x, depth + 1);
    match n.kind() {
        "integer" | "number" | "int_literal" => s[n.byte_range()].parse().ok(),
        "identifier" if &s[n.byte_range()] == param => Some(x),
        "parenthesized_expression" => child(n.named_child(0)?),
        "unary_operator" | "unary_expression" if n.child(0)?.kind() == "-" => {
            child(n.named_child(0)?)?.checked_neg()
        }
        "binary_operator" | "binary_expression" => {
            let left = child(n.child_by_field_name("left")?)?;
            let right = child(n.child_by_field_name("right")?)?;
            match n.child_by_field_name("operator")?.kind() {
                "+" => left.checked_add(right),
                "-" => left.checked_sub(right),
                "*" => left.checked_mul(right),
                "%" if left >= 0 && right > 0 => left.checked_rem(right),
                _ => None,
            }
        }
        _ => None,
    }
    .filter(|v| v.unsigned_abs() <= 9_007_199_254_740_991)
}

fn alternatives(
    path: &str,
    s: &str,
    function: Option<&str>,
    example: i64,
) -> Result<Vec<(String, Value)>> {
    let lang = match Path::new(path).extension().and_then(|e| e.to_str()) {
        Some("py") => "python",
        Some("js" | "cjs" | "mjs") => "javascript",
        Some("ts" | "cts" | "mts") => "typescript",
        Some("go") => "go",
        _ => return Err(unsupported()),
    };
    let tree = crate::grammar::parse_bounded(lang, s, Instant::now())
        .filter(|t| !t.root_node().has_error())
        .ok_or_else(unsupported)?;
    let mut cursor = tree.walk();
    let mut found = vec![];
    loop {
        let n = cursor.node();
        if matches!(
            n.kind(),
            "function_definition" | "function_declaration" | "arrow_function"
        ) {
            let name = n.child_by_field_name("name").or_else(|| {
                n.parent().and_then(|p| {
                    p.child_by_field_name("name")
                        .or_else(|| p.child_by_field_name("left"))
                })
            });
            if function.is_none_or(|f| name.is_some_and(|id| &s[id.byte_range()] == f)) {
                found.push(n);
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break;
            }
        }
        if cursor.node() == tree.root_node() {
            break;
        }
    }
    let [f] = found.as_slice() else {
        return Err(unsupported());
    };
    let arg = f
        .child_by_field_name("parameter")
        .or_else(|| {
            f.child_by_field_name("parameters")
                .filter(|p| p.named_child_count() == 1)?
                .named_child(0)
        })
        .ok_or_else(unsupported)?;
    let id = match arg.kind() {
        "identifier" => arg,
        "required_parameter"
            if lang == "typescript"
                && arg.child_by_field_name("value").is_none()
                && arg.child_by_field_name("type").is_none_or(|t| {
                    s[t.byte_range()].trim_start_matches(':').trim() == "number"
                }) =>
        {
            arg.child_by_field_name("pattern").ok_or_else(unsupported)?
        }
        "parameter_declaration"
            if lang == "go"
                && arg.named_child_count() == 2
                && arg
                    .child_by_field_name("type")
                    .is_some_and(|t| &s[t.byte_range()] == "int")
                && f.child_by_field_name("result")
                    .is_some_and(|t| &s[t.byte_range()] == "int") =>
        {
            arg.child_by_field_name("name").ok_or_else(unsupported)?
        }
        _ => return Err(unsupported()),
    };
    if id.kind() != "identifier" || example.unsigned_abs() > 9_007_199_254_740_991 {
        return Err(unsupported());
    }
    let param = &s[id.byte_range()];
    let body = f.child_by_field_name("body").ok_or_else(unsupported)?;
    let expr = if matches!(body.kind(), "block" | "statement_block") {
        if body.named_child_count() != 1 {
            return Err(unsupported());
        }
        body.named_child(0)
            .and_then(single_statement)
            .filter(|r| r.kind() == "return_statement" && r.named_child_count() == 1)
            .and_then(|r| r.named_child(0))
            .and_then(single_statement)
            .ok_or_else(unsupported)?
    } else {
        body
    };
    let apply = |x| eval(expr, s, param, x, 0);
    let y = apply(example).ok_or_else(unsupported)?;
    let mut variants = vec![];
    for slope in [1i64, 0, 2] {
        let offset = y - slope * example;
        if offset.unsigned_abs() > 9_007_199_254_740_991 {
            continue;
        }
        let mut replacement = match slope {
            0 => y.to_string(),
            1 => param.to_string(),
            _ => format!("{slope} * {param}"),
        };
        if slope != 0 && offset != 0 {
            replacement.push_str(&format!(
                " {} {}",
                if offset > 0 { "+" } else { "-" },
                offset.abs()
            ));
        }
        for x in [0, 1, 2, 3, 5, 10, example + 1] {
            let Some(original) = apply(x) else { continue };
            let alternative = x * slope + offset;
            if original == alternative || alternative.unsigned_abs() > 9_007_199_254_740_991 {
                continue;
            }
            let mut mutant = s.to_owned();
            mutant.replace_range(expr.byte_range(), &replacement);
            variants.push((mutant,json!({"alternative":util::redact(&replacement),"line":expr.start_position().row+1,"input":x,"current":original,"other":alternative})));
            break;
        }
    }
    if variants.is_empty() {
        return Err(unsupported());
    }
    Ok(variants)
}

fn single_statement(n: Node<'_>) -> Option<Node<'_>> {
    match n.kind() {
        "statement_list" | "expression_list" => {
            if n.named_child_count() == 1 {
                n.named_child(0)
            } else {
                None
            }
        }
        _ => Some(n),
    }
}

pub(crate) fn run(
    engine: &Engine,
    path: &str,
    argv: Vec<String>,
    function: Option<&str>,
    example: i64,
) -> Result<Value> {
    let root = &engine.root;
    let policy = &engine.policy;
    let _lock = util::RepoLock::acquire(root)?;
    if crate::policy::Policy::load(root)?.0.hash()? != policy.hash()? {
        return Err(SgError::fail(
            "policy_changed",
            "Reopen after a policy change.",
        ));
    }
    replay::validate(&argv)?;
    if !matches!(
        (
            exec::binary(&argv),
            Path::new(path).extension().and_then(|s| s.to_str())
        ),
        ("python" | "python3", Some("py"))
            | ("node", Some("js" | "mjs" | "cjs" | "ts" | "mts" | "cts"))
            | ("go", Some("go"))
    ) || crate::engine::is_test_path(path)
    {
        return Err(unsupported());
    }
    let files = index::file_map(&index::snapshot(root, policy.max_file_bytes)?);
    if !files.contains_key(path) {
        return Err(unsupported());
    }
    let mut inputs = Vec::new();
    let mut bytes = 0;
    for (key, hash) in &files {
        let data =
            util::read_bytes_limited(&util::resolve_inside(root, key)?, policy.max_file_bytes)?;
        bytes += data.len();
        if bytes > 64 * 1024 * 1024 || inputs.len() >= 4096 || util::sha256_hex(&data) != *hash {
            return Err(SgError::unverified(
                "challenge_inputs",
                "Project changed or exceeds 64 MiB or 4096 files.",
            ));
        }
        inputs.push((key, data));
    }
    let source = inputs
        .iter()
        .find(|(p, _)| p.as_str() == path)
        .and_then(|(_, b)| std::str::from_utf8(b).ok())
        .ok_or_else(unsupported)?;
    let variants = alternatives(path, source, function, example)?;
    let trial = |code: &str| -> Result<exec::RunReceipt> {
        let tmp = tempfile::tempdir_in(util::resolve_inside(root, ".slopgate")?)?;
        for (name, raw) in &inputs {
            if crate::mcp::cancellation()
                .or_else(|| engine.cancel.clone())
                .is_some_and(|f| f.load(std::sync::atomic::Ordering::Acquire))
            {
                return Err(SgError::unverified(
                    "cancelled",
                    "Test challenge cancelled.",
                ));
            }
            let file = util::resolve_inside(tmp.path(), name)?;
            util::write_trial_file(
                &file,
                if name.as_str() == path {
                    code.as_bytes()
                } else {
                    raw
                },
            )?;
        }
        let before = index::tree_hash(&index::snapshot(tmp.path(), policy.max_file_bytes)?);
        let spec = exec::RunSpec {
            argv: argv.clone(),
            cwd: tmp.path().to_path_buf(),
            timeout: Duration::from_millis(policy.command_timeout_ms.min(30000)),
            network: false,
            extra_env: exec::suite_env(),
            max_output: policy.max_log_bytes,
            shell: false,
            hermetic: true,
            cancel: crate::mcp::cancellation().or_else(|| engine.cancel.clone()),
        };
        let r = exec::run_recorded(root, policy, &spec, true)?;
        if index::tree_hash(&index::snapshot(tmp.path(), policy.max_file_bytes)?) != before {
            return Err(SgError::unverified(
                "challenge_inputs",
                "The suite changed the copy. Use a stable test fixture.",
            ));
        }
        Ok(r)
    };
    let green = trial(source)?;
    let (ids, _) = replay::outcome(&green, false)?;
    let mut results = Vec::new();
    let mut survived = 0;
    let mut unknown = 0;
    for (source, mut row) in variants {
        let r = trial(&source)?;
        let same =
            r.runner_hash == green.runner_hash && r.environment_hash == green.environment_hash;
        let state = if same && replay::outcome(&r, false).is_ok_and(|(cases, _)| cases == ids) {
            survived += 1;
            "SURVIVED"
        } else if same && replay::outcome(&r, true).is_ok_and(|(cases, _)| cases == ids) {
            "DETECTED"
        } else {
            unknown += 1;
            "UNVERIFIED"
        };
        row["status"] = json!(state);
        results.push(row);
    }
    if index::file_map(&index::snapshot(root, policy.max_file_bytes)?) != files {
        return Err(SgError::unverified(
            "tree_changed",
            "Inputs changed during challenge.",
        ));
    }
    Ok(
        json!({"status":if survived>0{"WEAK"}else if unknown>0{"UNVERIFIED"}else{"DETECTED"},"example":example,"survivors":survived,"unverified":unknown,"variants":results,"next":"Check distinguishing inputs against the requirement. Neither implementation is an oracle. No acceptance evidence created."}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn integer_challenges_preserve_typed_signatures() {
        for (path, source) in [
            (
                "sample.ts",
                "export const fee = (x: number): number => x * 3;",
            ),
            (
                "sample.go",
                "package sample\nfunc fee(x int) int { return x * 3 }\n",
            ),
        ] {
            let variants = alternatives(path, source, Some("fee"), 5).unwrap();
            assert_eq!(variants.len(), 3);
            for (code, witness) in variants {
                assert_eq!(
                    code,
                    source.replace("x * 3", witness["alternative"].as_str().unwrap())
                );
                assert_ne!(witness["current"], witness["other"]);
            }
        }
        assert!(alternatives(
            "a.go",
            "package a\nfunc f(x,y int) int {return x + y}\n",
            None,
            1
        )
        .is_err());
        assert!(alternatives("a.ts", "const f=(x: string)=>x + 2", None, 1).is_err());
        assert!(alternatives("a.js", "const f=x=>x + 2", None, i64::MAX).is_err());
    }
}
