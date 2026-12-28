//! Conservative checks for public contracts captured at begin_task.
pub(crate) mod usage;
use crate::{
    index::Index,
    rules::{Analysis, Finding},
    util, Result,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};

fn python(text: &str) -> Option<tree_sitter::Tree> {
    let tree = crate::grammar::parse_bounded("python", text, std::time::Instant::now())?;
    (!tree.root_node().has_error()).then_some(tree)
}
#[derive(serde::Serialize, serde::Deserialize, PartialEq, Clone)]
struct Signature(
    usize,
    usize,
    #[serde(default)] Vec<String>,
    #[serde(default)] Option<String>,
);
fn shape(n: tree_sitter::Node<'_>, src: &str) -> Option<String> {
    let body = n.child_by_field_name("body")?;
    let mut c = body.walk();
    let value = body
        .named_children(&mut c)
        .find(|v| v.kind() == "return_statement")?
        .named_child(0)?;
    match value.kind() {
        "dictionary" => {
            let mut keys = vec![];
            let mut cursor = value.walk();
            for p in value.named_children(&mut cursor) {
                let k = p.child_by_field_name("key")?;
                if k.kind() != "string" {
                    return None;
                }
                keys.push(src[k.byte_range()].trim_matches(['\'', '"']));
            }
            keys.sort_unstable();
            Some(format!("dict({})", keys.join(",")))
        }
        "tuple" => Some(format!("tuple({})", value.named_child_count())),
        "list" | "none" | "string" | "integer" | "float" => Some(value.kind().into()),
        _ => None,
    }
}
fn signatures(text: &str) -> BTreeMap<String, Signature> {
    let mut out = BTreeMap::new();
    let Some(tree) = python(text) else { return out };
    let root = tree.root_node();
    let mut cursor = root.walk();
    for n in root
        .named_children(&mut cursor)
        .filter(|n| n.kind() == "function_definition")
    {
        let (Some(name), Some(params)) = (
            n.child_by_field_name("name"),
            n.child_by_field_name("parameters"),
        ) else {
            continue;
        };
        let name = &text[name.byte_range()];
        if name.starts_with('_') {
            continue;
        }
        let mut c = params.walk();
        let mut min = 0;
        let mut names = vec![];
        let mut simple = true;
        for arg in params.named_children(&mut c) {
            match arg.kind() {
                "identifier" | "typed_parameter" => min += 1,
                "default_parameter" | "typed_default_parameter" => {}
                _ => simple = false,
            }
            let id = if arg.kind() == "identifier" {
                Some(arg)
            } else {
                arg.child_by_field_name("name")
                    .or_else(|| arg.named_child(0))
            };
            if let Some(id) = id.filter(|id| id.kind() == "identifier") {
                names.push(text[id.byte_range()].to_string());
            } else {
                simple = false;
            }
        }
        if simple {
            out.insert(
                name.to_owned(),
                Signature(min, names.len(), names, shape(n, text)),
            );
        }
    }
    out
}
fn schema(text: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(text).ok()?;
    let props = v["properties"].as_object()?;
    let types: BTreeMap<_, _> = props.iter().map(|(k, v)| (k, v["type"].as_str())).collect();
    Some(json!({"types":types,"required":v["required"]}))
}
pub fn capture(path: &str, text: &str) -> Option<String> {
    let api = if js_language(path).is_some() && !crate::engine::is_test_path(path) {
        let names = exports(path, text)?;
        if names.is_empty() {
            return None;
        }
        json!(names)
    } else if path.ends_with(".schema.json") {
        schema(text)?
    } else if path.ends_with(".py") && !crate::engine::is_test_path(path) {
        let symbols = signatures(text);
        if symbols.is_empty() {
            return None;
        }
        json!(symbols)
    } else {
        return None;
    };
    Some(format!("api:{}", json!([path, api])))
}
fn issue(path: &str, line: u32, why: String, fix: &str, blocking: bool) -> Finding {
    Finding {
        rule_id: 102,
        slug: "contract_change".into(),
        title: "Public contract changed".into(),
        class: "V".into(),
        blocking,
        disposition: "new".into(),
        path: path.into(),
        line,
        message: why.clone(),
        diagnostic: why,
        remediation: fix.into(),
        applicability: "applicable".into(),
    }
}
fn js_language(path: &str) -> Option<&'static str> {
    match path.rsplit('.').next()? {
        "js" | "jsx" | "mjs" => Some("javascript"),
        "ts" => Some("typescript"),
        "tsx" => Some("tsx"),
        _ => None,
    }
}
type Exports = BTreeMap<String, Option<usize>>;
fn js_arity(declaration: tree_sitter::Node<'_>) -> Option<usize> {
    if !matches!(
        declaration.kind(),
        "function_declaration" | "arrow_function" | "function_expression"
    ) {
        return None;
    }
    if declaration.child_by_field_name("parameter").is_some() {
        return Some(1);
    }
    let params = declaration.child_by_field_name("parameters")?;
    let mut c = params.walk();
    let mut count = 0;
    for arg in params.named_children(&mut c) {
        match arg.kind() {
            "identifier" => count += 1,
            "required_parameter"
                if arg.child_by_field_name("value").is_none()
                    && arg
                        .child_by_field_name("pattern")
                        .is_some_and(|p| p.kind() == "identifier") =>
            {
                count += 1
            }
            "comment" => {}
            _ => return None,
        }
    }
    Some(count)
}
fn exports(path: &str, text: &str) -> Option<Exports> {
    let tree = crate::grammar::parse_bounded(js_language(path)?, text, std::time::Instant::now())?;
    let root = tree.root_node();
    if root.has_error() {
        return None;
    }
    let mut names = Exports::new();
    let mut c = root.walk();
    for n in root
        .named_children(&mut c)
        .filter(|n| n.kind() == "export_statement")
    {
        if n.child_by_field_name("source").is_some() {
            return None;
        }
        let mut x = n.walk();
        if n.children(&mut x).any(|n| n.kind() == "default") {
            names.insert(
                "default".into(),
                n.child_by_field_name("declaration").and_then(js_arity),
            );
            continue;
        }
        if let Some(d) = n.child_by_field_name("declaration") {
            if let Some(id) = d.child_by_field_name("name") {
                names.insert(text[id.byte_range()].to_owned(), js_arity(d));
            }
            if matches!(d.kind(), "lexical_declaration" | "variable_declaration") {
                let mut x = d.walk();
                for item in d.named_children(&mut x) {
                    if let Some(id) = item
                        .child_by_field_name("name")
                        .filter(|n| n.kind() == "identifier")
                    {
                        names.insert(
                            text[id.byte_range()].to_owned(),
                            item.child_by_field_name("value").and_then(js_arity),
                        );
                    }
                }
            }
        } else if let Some(clause) = n.named_child(0).filter(|n| n.kind() == "export_clause") {
            let mut x = clause.walk();
            for spec in clause.named_children(&mut x) {
                if let Some(id) = spec
                    .child_by_field_name("alias")
                    .or_else(|| spec.child_by_field_name("name"))
                {
                    names.insert(text[id.byte_range()].to_owned(), None);
                }
            }
        }
    }
    Some(names)
}

fn js_consumers(
    graph: &crate::graph::Graph,
    path: &str,
    text: &str,
    provider: &str,
    removed: &[&str],
    arities: &BTreeMap<String, (usize, usize)>,
    out: &mut Vec<Finding>,
) {
    let Some(tree) = js_language(path)
        .and_then(|l| crate::grammar::parse_bounded(l, text, std::time::Instant::now()))
    else {
        return;
    };
    let root = tree.root_node();
    if root.has_error() {
        return;
    }
    let mut calls = BTreeMap::new();
    let mut namespaces = std::collections::BTreeSet::new();
    let mut c = root.walk();
    for n in root
        .named_children(&mut c)
        .filter(|n| n.kind() == "import_statement")
    {
        let Some(src) = n.child_by_field_name("source") else {
            continue;
        };
        let raw = text[src.byte_range()].trim_matches(['\'', '"']);
        let (target, resolved) = crate::graph::resolve_target(graph, path, "typescript", raw);
        if !resolved || target != provider {
            continue;
        }
        let Some(clause) = n.named_child(0).filter(|n| n.kind() == "import_clause") else {
            continue;
        };
        let mut x = clause.walk();
        for binding in clause.named_children(&mut x) {
            let mut names = vec![];
            if binding.kind() == "identifier" {
                names.push(("default", &text[binding.byte_range()]));
            }
            if binding.kind() == "namespace_import" {
                if let Some(id) = binding.named_child(0) {
                    namespaces.insert(&text[id.byte_range()]);
                }
            }
            if binding.kind() == "named_imports" {
                let mut y = binding.walk();
                for spec in binding.named_children(&mut y) {
                    if let Some(name) = spec.child_by_field_name("name") {
                        names.push((
                            &text[name.byte_range()],
                            &text[spec
                                .child_by_field_name("alias")
                                .unwrap_or(name)
                                .byte_range()],
                        ));
                    }
                }
            }
            for (name, local) in names {
                if let Some(change) = arities.get(name) {
                    calls.insert(local, *change);
                }
                if !removed.contains(&name) {
                    continue;
                }
                out.push(issue(
                    path,
                    binding.start_position().row as u32 + 1,
                    format!("{provider} no longer exports {name}"),
                    "Update this import or restore the export. Run the project type checker.",
                    target == provider,
                ));
            }
        }
    }
    if calls.is_empty() && namespaces.is_empty() {
        return;
    }
    let mut cursor = root.walk();
    loop {
        let call = cursor.node();
        if call.kind() == "member_expression" {
            if let Some((ns, field)) = text[call.byte_range()].split_once('.') {
                if namespaces.contains(ns) && removed.contains(&field) {
                    out.push(issue(
                        path,
                        call.start_position().row as u32 + 1,
                        format!("{provider} no longer exports {field}"),
                        "Check the namespace import and update this reference.",
                        false,
                    ));
                }
            }
        }
        if call.kind() == "call_expression" {
            if let (Some(f), Some(args)) = (
                call.child_by_field_name("function"),
                call.child_by_field_name("arguments"),
            ) {
                let local = &text[f.byte_range()];
                if let Some(&(was, now)) = calls.get(local).or_else(|| {
                    let (ns, field) = local.split_once('.')?;
                    namespaces
                        .contains(ns)
                        .then(|| arities.get(field))
                        .flatten()
                }) {
                    let mut c = args.walk();
                    if !usage::shadowed(call, text, local)
                        && args.named_child_count() == was
                        && args
                            .named_children(&mut c)
                            .all(|a| !matches!(a.kind(), "comment" | "spread_element"))
                    {
                        out.push(issue(path,call.start_position().row as u32+1,format!("{local} receives {was} arguments. {provider} now declares {now}."),"Confirm the imported function signature and update this call. Check for shadowing.",false));
                    }
                }
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

fn accepts(sig: &Signature, pos: usize, kw: &[&str]) -> bool {
    if pos > sig.1 {
        return false;
    }
    if kw.is_empty() {
        return pos >= sig.0;
    }
    sig.2.len() == sig.1
        && kw.iter().all(|k| sig.2[pos..].iter().any(|n| n == k))
        && sig
            .2
            .iter()
            .take(sig.0)
            .skip(pos)
            .all(|k| kw.contains(&k.as_str()))
}

pub(crate) fn absolute_module(path: &str, raw: &str) -> Option<String> {
    let tail = raw.trim_start_matches('.');
    let levels = raw.len() - tail.len();
    if levels == 0 {
        return Some(raw.to_owned());
    }
    let mut parts: Vec<_> = path.split('/').collect();
    if levels >= parts.len() {
        return None;
    }
    parts.truncate(parts.len() - levels);
    if !tail.is_empty() {
        parts.push(tail);
    }
    Some(parts.join("."))
}

fn consumers(
    path: &str,
    text: &str,
    module: &str,
    changes: &BTreeMap<String, (Signature, Option<&Signature>)>,
    out: &mut Vec<Finding>,
) {
    let Some(tree) = python(text) else { return };
    let root = tree.root_node();
    let mut c = root.walk();
    let mut bindings = BTreeMap::new();
    let mut modules = std::collections::BTreeSet::new();
    for n in root
        .named_children(&mut c)
        .filter(|n| matches!(n.kind(), "import_statement" | "import_from_statement"))
    {
        let from = n
            .child_by_field_name("module_name")
            .and_then(|m| absolute_module(path, &text[m.byte_range()]));
        let mut x = n.walk();
        for item in n.children_by_field_name("name", &mut x) {
            let id = item.child_by_field_name("name").unwrap_or(item);
            let name = &text[id.byte_range()];
            let local = item.child_by_field_name("alias").unwrap_or(id);
            if (n.kind() == "import_statement" && name == module)
                || from
                    .as_ref()
                    .is_some_and(|base| format!("{base}.{name}") == module)
            {
                modules.insert(&text[local.byte_range()]);
            }
            if from.as_deref() != Some(module) {
                continue;
            }
            if let Some((old, next)) = changes.get(name) {
                if let Some(next) = next {
                    bindings.insert(&text[local.byte_range()], (old, *next));
                } else {
                    out.push(issue(path,id.start_position().row as u32+1,format!("Check import of {name} from {module}. Its previous definition is absent or complex."),"Update the import or confirm the replacement binding.",false));
                }
            }
        }
    }
    if bindings.is_empty() && modules.is_empty() {
        return;
    }
    let mut c = root.walk();
    loop {
        let n = c.node();
        if n.kind() == "attribute" {
            if let Some((ns, key)) = text[n.byte_range()].rsplit_once('.') {
                if modules.contains(ns) && changes.get(key).is_some_and(|(_, sig)| sig.is_none()) {
                    out.push(issue(
                        path,
                        n.start_position().row as u32 + 1,
                        format!("Check {ns}.{key} after the change to {module}."),
                        "Confirm the module still provides this attribute.",
                        false,
                    ));
                }
            }
        }
        if n.kind() == "call" {
            if let (Some(f), Some(args)) = (
                n.child_by_field_name("function"),
                n.child_by_field_name("arguments"),
            ) {
                let name = &text[f.byte_range()];
                if let Some((old, new)) = bindings.get(name).copied().or_else(|| {
                    let (ns, key) = name.rsplit_once('.')?;
                    if !modules.contains(ns) {
                        return None;
                    }
                    let (prev, next) = changes.get(key)?;
                    Some((prev, (*next)?))
                }) {
                    let mut pos = 0;
                    let mut kw = vec![];
                    let mut simple = true;
                    let mut x = args.walk();
                    for arg in args.named_children(&mut x) {
                        match arg.kind() {
                            "keyword_argument" => {
                                if let Some(k) = arg.child_by_field_name("name") {
                                    kw.push(&text[k.byte_range()])
                                }
                            }
                            "list_splat" | "dictionary_splat" => simple = false,
                            "comment" => {}
                            _ => pos += 1,
                        }
                    }
                    if simple
                        && !usage::shadowed(n, text, name)
                        && accepts(old, pos, &kw)
                        && !accepts(new, pos, &kw)
                    {
                        let top = n.parent().is_some_and(|p| {
                            p.kind() == "expression_statement" && p.parent() == Some(root)
                        });
                        let bound = !name.contains('.')
                            && text
                                .split(|c: char| !c.is_alphanumeric() && c != '_')
                                .filter(|s| *s == name)
                                .take(3)
                                .count()
                                == 2;
                        let why = if kw.is_empty() {
                            format!(
                                "{name} receives {pos} positional arguments but now expects {}..{}",
                                new.0, new.1
                            )
                        } else {
                            format!(
                                "{name} no longer accepts this argument list. Check keywords {}",
                                kw.join(", ")
                            )
                        };
                        out.push(issue(path,n.start_position().row as u32+1,why,"Update this caller or preserve backward compatibility, then test the public API.",top&&bound));
                    }
                }
            }
        }
        if c.goto_first_child() {
            continue;
        }
        while !c.goto_next_sibling() {
            if !c.goto_parent() {
                return;
            }
        }
    }
}

pub fn check(
    root: &Path,
    a: &Analysis,
    index: &Index,
    fingerprints: &[String],
) -> Result<Vec<Finding>> {
    let mut out = vec![];
    let mut graph = crate::graph::Graph::default();
    crate::graph::configure(&mut graph, root);
    for f in &index.files {
        graph.node(&f.path, "file", &f.language, false);
    }
    for raw in fingerprints.iter().filter_map(|s| s.strip_prefix("api:")) {
        let (path, old): (String, Value) = serde_json::from_str(raw)?;
        let Some(file) = a.files.iter().find(|f| {
            f.path == path
                && matches!(
                    f.change,
                    crate::rules::ChangeKind::Modified | crate::rules::ChangeKind::Deleted
                )
        }) else {
            continue;
        };
        if path.ends_with(".schema.json") {
            let now = schema(&file.text).unwrap_or(Value::Null);
            for (key, ty) in old["types"].as_object().into_iter().flatten() {
                if now["types"].get(key).is_none() || ty.is_string() && now["types"][key] != *ty {
                    out.push(issue(
                        &path,
                        1,
                        format!("Removed or changed property {key}"),
                        "Restore the property or version the public schema.",
                        true,
                    ));
                }
            }
            for field in now["required"].as_array().into_iter().flatten() {
                if !old["required"]
                    .as_array()
                    .is_some_and(|xs| xs.contains(field))
                {
                    out.push(issue(
                        &path,
                        1,
                        format!("New required property {field}"),
                        "Make the field optional or version the input schema.",
                        true,
                    ));
                }
            }
            continue;
        }
        let js = js_language(&path).is_some();

        let mut removed = vec![];
        let mut arities = BTreeMap::new();
        let mut changes = BTreeMap::new();
        let now = if js {
            BTreeMap::new()
        } else {
            signatures(&file.text)
        };
        if js {
            let Some(exports) = exports(&path, &file.text) else {
                continue;
            };
            for (name, value) in old.as_object().into_iter().flatten() {
                match exports.get(name) {
                    None => removed.push(name.as_str()),
                    Some(Some(count)) => {
                        if let Some(was) = value.as_u64().filter(|v| *v != *count as u64) {
                            arities.insert(name.clone(), (was as usize, *count));
                        }
                    }
                    _ => {}
                }
            }
            // Older baselines captured exported names without arities.
            removed.extend(
                old.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter(|k| !exports.contains_key(*k)),
            );
        } else {
            for (name, arity) in old.as_object().into_iter().flatten() {
                let prev: Signature = serde_json::from_value(arity.clone())?;
                let next = now.get(name);
                if next == Some(&prev) {
                    continue;
                }
                if let Some(now) = next {
                    if prev.0 < now.0 && prev.1 == now.1 {
                        out.push(issue(
                            &path,
                            1,
                            format!("Removed parameter default on {name}"),
                            "Check calls that omit optional arguments.",
                            false,
                        ));
                    }
                    if prev.3.is_some() && now.3.is_some() && prev.3 != now.3 {
                        out.push(issue(
                            &path,
                            1,
                            format!("Return shape changed on {name}"),
                            "Check tuple unpacking, keys and result types.",
                            false,
                        ));
                    }
                }
                if next.is_none() {
                    out.push(issue(
                        &path,
                        1,
                        format!("Public function {name} no longer has a simple signature"),
                        "Check callers for a removed or dynamically defined API.",
                        false,
                    ));
                }
                changes.insert(name.clone(), (prev, next));
            }
        }
        if removed.is_empty() && arities.is_empty() && changes.is_empty() {
            continue;
        }
        let routes = routes(root, index, &graph, &path, js)?;
        for item in index.files.iter().filter(|f| {
            f.path != path
                && f.parsed.is_some()
                && if js {
                    js_language(&f.path).is_some()
                } else {
                    f.path.ends_with(".py")
                }
        }) {
            let data = std::fs::read(util::resolve_inside(root, &item.path)?)?;
            if util::sha256_hex(&data) != item.hash {
                return Err(crate::SgError::unverified(
                    "tree_changed",
                    "Caller changed during verification",
                ));
            }
            let text = String::from_utf8_lossy(&data);
            if !text.contains("import") {
                continue;
            }
            for (provider, aliases) in &routes {
                if provider == &item.path {
                    continue;
                }
                let mapped = |name: &str| -> Option<String> {
                    if aliases.is_empty() {
                        Some(name.into())
                    } else {
                        aliases.get(name).cloned()
                    }
                };
                if js {
                    let deleted = removed.iter().filter_map(|n| mapped(n)).collect::<Vec<_>>();
                    let deleted = deleted.iter().map(String::as_str).collect::<Vec<_>>();
                    let args = arities
                        .iter()
                        .filter_map(|(k, v)| Some((mapped(k)?, *v)))
                        .collect();
                    js_consumers(
                        &graph, &item.path, &text, provider, &deleted, &args, &mut out,
                    );
                } else {
                    let module = provider
                        .trim_end_matches(".py")
                        .trim_end_matches("/__init__")
                        .replace('/', ".");
                    let signatures = changes
                        .iter()
                        .filter_map(|(k, v)| Some((mapped(k)?, v.clone())))
                        .collect();
                    consumers(&item.path, &text, &module, &signatures, &mut out);
                    if let Some(short) = module.strip_prefix("src.") {
                        consumers(&item.path, &text, short, &signatures, &mut out);
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Map provider symbols to names exposed by local barrels. Never follow a
/// source-supplied path outside the index.
fn routes(
    root: &Path,
    index: &Index,
    graph: &crate::graph::Graph,
    provider: &str,
    js: bool,
) -> Result<BTreeMap<String, BTreeMap<String, String>>> {
    let mut routes = BTreeMap::from([(provider.to_owned(), BTreeMap::<String, String>::new())]);
    let mut edges = vec![];
    for f in &index.files {
        if !(if js {
            js_language(&f.path).is_some()
                && f.parsed.as_ref().is_some_and(|p| !p.imports.is_empty())
        } else {
            f.path.ends_with("__init__.py")
        }) {
            continue;
        }
        let bytes = util::read_bytes_limited(&util::resolve_inside(root, &f.path)?, f.bytes)?;
        if util::sha256_hex(&bytes) != f.hash {
            return Err(crate::SgError::unverified(
                "tree_changed",
                "Re-export changed",
            ));
        }
        let src = String::from_utf8_lossy(&bytes);
        if !src.contains(if js { "export" } else { "import" }) {
            continue;
        }
        let lang = js_language(&f.path).unwrap_or("python");
        let Some(tree) = crate::grammar::parse_bounded(lang, &src, std::time::Instant::now())
        else {
            continue;
        };
        let mut c = tree.walk();
        for n in tree
            .root_node()
            .named_children(&mut c)
            .filter(|n| matches!(n.kind(), "export_statement" | "import_from_statement"))
        {
            let Some(lit) = n.child_by_field_name(if js { "source" } else { "module_name" }) else {
                continue;
            };
            let raw = src[lit.byte_range()].trim_matches(['\'', '"']);
            let (target, ok) = crate::graph::resolve_target(graph, &f.path, lang, raw);
            if !ok || target == f.path {
                continue;
            }
            let mut names = BTreeMap::new();
            let mut cursor = n.walk();
            loop {
                let item = cursor.node();
                if matches!(
                    item.kind(),
                    "export_specifier" | "aliased_import" | "dotted_name"
                ) && item != lit
                    && item.parent().is_none_or(|p| p.kind() != "aliased_import")
                {
                    let id = item.child_by_field_name("name").unwrap_or(item);
                    let alias = item.child_by_field_name("alias").unwrap_or(id);
                    names.insert(
                        src[id.byte_range()].to_owned(),
                        src[alias.byte_range()].to_owned(),
                    );
                }
                if cursor.goto_first_child() {
                    continue;
                }
                while !cursor.goto_next_sibling() {
                    if !cursor.goto_parent() {
                        break;
                    }
                }
                if cursor.node() == n {
                    break;
                }
            }
            if !names.is_empty() || src[n.byte_range()].contains('*') {
                edges.push((target, f.path.clone(), names));
            }
        }
    }
    for _ in 0..8 {
        let mut changed = false;
        for (from, to, names) in &edges {
            if routes.len() >= 128 {
                break;
            }
            let Some(prior) = routes.get(from) else {
                continue;
            };
            if to == provider {
                continue;
            }
            let composed = if prior.is_empty() {
                names.clone()
            } else if names.is_empty() {
                prior.clone()
            } else {
                prior
                    .iter()
                    .filter_map(|(k, v)| Some((k.clone(), names.get(v)?.clone())))
                    .collect()
            };
            if composed.is_empty() && !names.is_empty() {
                continue;
            }
            if !routes.contains_key(to) {
                routes.insert(to.clone(), composed);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    Ok(routes)
}

pub(crate) fn native(
    root: &Path,
    policy: &crate::policy::Policy,
    index: &Index,
) -> Result<Vec<Finding>> {
    use crate::exec::{self, RunSpec};
    let mut out = vec![];
    if policy.native_checkers.is_empty() {
        return Ok(out);
    }
    if crate::policy::Policy::load(root)?.0.hash()? != policy.hash()? {
        return Err(crate::SgError::fail(
            "policy_changed",
            "Reopen after a policy change",
        ));
    }
    for name in &policy.native_checkers {
        let args: &[&str] = match name.as_str() {
            "tsc" => &["tsc", "--noEmit", "--pretty", "false"],
            "mypy" => &["mypy", "--no-incremental", "."],
            "pyright" => &["pyright", "--outputjson"],
            "go" => &["go", "vet", "./..."],
            "cargo" => &[
                "cargo",
                "check",
                "--offline",
                "--locked",
                "--message-format=json",
            ],
            _ => return Err(crate::SgError::fail("checker", "Unknown checker")),
        };
        let run = exec::run(
            root,
            policy,
            &RunSpec {
                argv: args.iter().map(|s| s.to_string()).collect(),
                cwd: root.into(),
                timeout: std::time::Duration::from_millis(policy.command_timeout_ms),
                network: false,
                extra_env: exec::suite_env(),
                max_output: policy.max_log_bytes,
                shell: false,
                hermetic: true,
                cancel: crate::mcp::cancellation(),
            },
        )?;
        if run.status == "UNVERIFIED" {
            return Err(crate::SgError::unverified(
                "checker",
                "Native checker timed out, cancelled or exceeded output budget",
            ));
        }
        if run.exit != Some(0) {
            let read = |stream: &str| -> Result<String> {
                let p = util::resolve_inside(
                    root,
                    &format!(".slopgate/logs/{}/{}.bin.safe", run.id, stream),
                )?;
                Ok(String::from_utf8_lossy(&util::read_bytes_limited(
                    &p,
                    policy.max_log_bytes.saturating_mul(2),
                )?)
                .into_owned())
            };
            let stdout = read("stdout")?;
            let stderr = read("stderr")?;
            let mut messages = vec![];
            if name == "cargo" {
                for line in stdout.lines() {
                    let Ok(doc) = serde_json::from_str::<Value>(line) else {
                        continue;
                    };
                    let msg = &doc["message"];
                    if msg["level"] == "error" {
                        messages.push((
                            msg["spans"][0]["file_name"]
                                .as_str()
                                .unwrap_or("cargo")
                                .to_owned(),
                            msg["spans"][0]["line_start"].as_u64().unwrap_or(1) as u32,
                            msg["message"]
                                .as_str()
                                .unwrap_or("compiler error")
                                .to_owned(),
                        ));
                    }
                }
            } else if name == "pyright" {
                if let Ok(doc) = serde_json::from_str::<Value>(&stdout) {
                    for d in doc["generalDiagnostics"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|d| d["severity"] == "error")
                    {
                        messages.push((
                            d["file"].as_str().unwrap_or("pyright").to_owned(),
                            d["range"]["start"]["line"]
                                .as_u64()
                                .unwrap_or(0)
                                .saturating_add(1) as u32,
                            d["message"].as_str().unwrap_or("type error").to_owned(),
                        ));
                    }
                }
            } else {
                for line in stdout
                    .lines()
                    .chain(stderr.lines())
                    .filter(|s| {
                        s.contains("error TS")
                            || s.contains(": error:")
                            || name == "go" && s.contains(".go:")
                    })
                    .take(32)
                {
                    let (path, tail) = line.split_once(['(', ':']).unwrap_or((name, line));
                    let num = tail
                        .split([':', ','])
                        .next()
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(1);
                    messages.push((path.into(), num, line.into()));
                }
            }
            if messages.is_empty() {
                return Err(crate::SgError::unverified(
                    "checker",
                    format!(
                        "{name} failed without recognized diagnostics. Log {}",
                        run.id
                    ),
                ));
            }
            for (path, line, msg) in messages.into_iter().take(32) {
                let mut f = issue(
                    &util::redact(&path),
                    line,
                    format!("{name}: {}", crate::engine::clip(&util::redact(&msg), 320)),
                    "Resolve the compiler diagnostic and rerun the checker.",
                    true,
                );
                f.slug = "native_diagnostic".into();
                out.push(f);
            }
        }
    }
    if crate::index::tree_hash(index)
        != crate::index::tree_hash(&crate::index::snapshot(root, policy.max_file_bytes)?)
    {
        return Err(crate::SgError::unverified(
            "tree_changed",
            "Checker modified indexed inputs",
        ));
    }
    Ok(out)
}
