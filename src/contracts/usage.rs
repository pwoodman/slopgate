//! Import and call evidence from already disclosed, redacted inspection pages.
//! Never load files based on names supplied by source code or a traceback.
use super::{absolute_module, js_language};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Node;

struct Page<'a> {
    first: usize,
    path: &'a str,
    source: &'a str,
    tree: tree_sitter::Tree,
}

fn page(v: &Value) -> Option<Page<'_>> {
    let path = v["path"].as_str()?;
    if v["redacted"] == true {
        return None;
    }
    let source = v["text"].as_str()?;
    let lang = if path.ends_with(".py") {
        "python"
    } else {
        js_language(path)?
    };
    let tree = crate::grammar::parse_bounded(lang, source, std::time::Instant::now())?;
    Some(Page {
        first: v["from"].as_u64().unwrap_or(1) as usize,
        path,
        source,
        tree,
    })
}

fn brief(text: &str, limit: usize) -> String {
    let text = text.lines().map(str::trim).collect::<Vec<_>>().join(" ");
    if text.len() <= limit {
        text
    } else {
        format!("{}...", &text[..text.floor_char_boundary(limit)])
    }
}

fn declarations(p: &Page<'_>) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let root = p.tree.root_node();
    let mut cursor = root.walk();
    for n in root.named_children(&mut cursor) {
        let n = n.child_by_field_name("definition").unwrap_or(n);
        if !matches!(n.kind(), "function_definition" | "class_definition") {
            continue;
        }
        let Some(id) = n.child_by_field_name("name") else {
            continue;
        };
        let name = &p.source[id.byte_range()];
        let params = n
            .child_by_field_name("parameters")
            .filter(|v| !v.has_error())
            .map(|v| brief(&p.source[v.byte_range()], 80))
            .unwrap_or_default();
        map.insert(
            name.to_owned(),
            format!(
                "{}:{} {name}{params}",
                p.path,
                id.start_position().row + p.first
            ),
        );
        if n.kind() == "class_definition" {
            let Some(body) = n.child_by_field_name("body") else {
                continue;
            };
            let mut members = body.walk();
            for member in body.named_children(&mut members) {
                let method = member.child_by_field_name("definition").unwrap_or(member);
                if method.kind() != "function_definition" {
                    continue;
                }
                let (Some(key), Some(arguments)) = (
                    method.child_by_field_name("name"),
                    method.child_by_field_name("parameters"),
                ) else {
                    continue;
                };
                if arguments.has_error() {
                    continue;
                }
                let full = format!("{name}.{}", &p.source[key.byte_range()]);
                let sig = format!(
                    "{}:{} {full}{}",
                    p.path,
                    key.start_position().row + p.first,
                    brief(&p.source[arguments.byte_range()], 80)
                );
                if &p.source[key.byte_range()] == "__init__" {
                    map.insert(name.to_string(), sig.clone());
                }
                map.insert(full, sig);
            }
        }
    }
    map
}

fn js_bindings(caller: &Page<'_>, provider: &Page<'_>) -> BTreeMap<String, String> {
    let mut defs = BTreeMap::new();
    let mut bound = BTreeMap::new();
    let src = provider.source;
    let mut c = provider.tree.walk();
    for export in provider
        .tree
        .root_node()
        .named_children(&mut c)
        .filter(|n| n.kind() == "export_statement")
    {
        let Some(decl) = export.child_by_field_name("declaration") else {
            continue;
        };
        let default = src[export.start_byte()..decl.start_byte()]
            .split_whitespace()
            .any(|s| s == "default");
        let mut add = |id: Node<'_>, f: Node<'_>| {
            let name = &src[id.byte_range()];
            if id.kind() != "identifier" {
                return;
            }
            let Some(params) = f
                .child_by_field_name("parameters")
                .or_else(|| f.child_by_field_name("parameter"))
            else {
                return;
            };
            if params.has_error() {
                return;
            }
            let args = brief(&src[params.byte_range()], 80);
            let args = if args.starts_with('(') {
                args
            } else {
                format!("({args})")
            };
            defs.insert(
                if default { "default" } else { name },
                format!(
                    "{}:{} {name}{args}",
                    provider.path,
                    id.start_position().row + provider.first
                ),
            );
        };
        if decl.kind() == "function_declaration" {
            if let Some(id) = decl.child_by_field_name("name") {
                add(id, decl)
            }
        } else if decl.kind() == "lexical_declaration" {
            let mut cc = decl.walk();
            for var in decl.named_children(&mut cc) {
                if let (Some(id), Some(value)) = (
                    var.child_by_field_name("name"),
                    var.child_by_field_name("value"),
                ) {
                    add(id, value);
                }
            }
        }
    }
    let file = provider.path.replace('\\', "/");
    let base = file.rsplit_once('.').map_or(file.as_str(), |p| p.0);
    let path = caller.path.replace('\\', "/");
    let src = caller.source;
    let mut cursor = caller.tree.walk();
    'imports: for n in caller
        .tree
        .root_node()
        .named_children(&mut cursor)
        .filter(|n| n.kind() == "import_statement" && !n.has_error())
    {
        let Some(literal) = n.child_by_field_name("source") else {
            continue;
        };
        let raw = src[literal.byte_range()].trim_matches(['\'', '"']);
        if !raw.starts_with("./") && !raw.starts_with("../") {
            continue;
        }
        let mut parts: Vec<_> = path.split('/').collect();
        parts.pop();
        for part in raw.split('/') {
            match part {
                "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        continue 'imports;
                    }
                }
                _ => parts.push(part),
            }
        }
        let target = parts.join("/");
        if target != file && target != base && format!("{target}/index") != base {
            continue;
        }
        let Some(clause) = n.named_child(0).filter(|v| v.kind() == "import_clause") else {
            continue;
        };
        let mut items = clause.walk();
        for item in clause.named_children(&mut items) {
            match item.kind() {
                "identifier" => {
                    if let Some(d) = defs.get("default") {
                        bound.insert(src[item.byte_range()].to_string(), d.clone());
                    }
                }
                "namespace_import" => {
                    if let Some(id) = item.named_child(0) {
                        for (key, d) in &defs {
                            bound.insert(format!("{}.{key}", &src[id.byte_range()]), d.clone());
                        }
                    }
                }
                "named_imports" => {
                    let mut specs = item.walk();
                    for spec in item.named_children(&mut specs) {
                        let Some(name) = spec.child_by_field_name("name") else {
                            continue;
                        };
                        if let Some(d) = defs.get(&src[name.byte_range()]) {
                            let local = spec.child_by_field_name("alias").unwrap_or(name);
                            bound.insert(src[local.byte_range()].to_string(), d.clone());
                        }
                    }
                }
                _ => {}
            }
        }
    }
    bound
}

fn bindings(caller: &Page<'_>, provider: &Page<'_>) -> BTreeMap<String, String> {
    if js_language(caller.path).is_some() && js_language(provider.path).is_some() {
        return js_bindings(caller, provider);
    }
    if !caller.path.ends_with(".py") || !provider.path.ends_with(".py") {
        return BTreeMap::new();
    }
    let path = provider.path.replace('\\', "/");
    let module = path
        .trim_end_matches(".py")
        .trim_end_matches("/__init__")
        .replace('/', ".");
    let defs = declarations(provider);
    let mut bound = BTreeMap::new();
    let root = caller.tree.root_node();
    let mut c = root.walk();
    let source = caller.source;
    for n in root.named_children(&mut c) {
        if n.has_error() || !matches!(n.kind(), "import_statement" | "import_from_statement") {
            continue;
        }
        let base = n.child_by_field_name("module_name").and_then(|m| {
            absolute_module(&caller.path.replace('\\', "/"), &source[m.byte_range()])
        });
        if n.kind() == "import_from_statement" && base.is_none() {
            continue;
        }
        let mut nodes = n.walk();
        for item in n.children_by_field_name("name", &mut nodes) {
            let original = item.child_by_field_name("name").unwrap_or(item);
            let name = &source[original.byte_range()];
            let local = &source[item
                .child_by_field_name("alias")
                .unwrap_or(original)
                .byte_range()];
            if base.as_deref() == Some(module.as_str()) {
                if let Some(def) = defs.get(name) {
                    bound.insert(local.to_owned(), def.clone());
                    let prefix = format!("{name}.");
                    for (key, method) in &defs {
                        if let Some(suffix) = key.strip_prefix(&prefix) {
                            bound.insert(format!("{local}.{suffix}"), method.clone());
                        }
                    }
                }
            } else if base
                .as_ref()
                .map_or_else(|| name == module, |b| format!("{b}.{name}") == module)
            {
                for (key, def) in &defs {
                    bound.insert(format!("{local}.{key}"), def.clone());
                }
            }
        }
    }
    bound
}

fn example<'a>(call: Node<'a>, source: &str) -> Node<'a> {
    let mut parent = call.parent();
    while let Some(n) = parent {
        if matches!(
            n.kind(),
            "assert_statement" | "assignment" | "variable_declarator"
        ) {
            return n;
        }
        if n.kind() == "call"
            && n.child_by_field_name("function").is_some_and(|f| {
                source[f.byte_range()]
                    .rsplit('.')
                    .next()
                    .is_some_and(|s| s.starts_with("assert"))
            })
        {
            return n;
        }
        if matches!(
            n.kind(),
            "block" | "expression_statement" | "function_definition"
        ) {
            break;
        }
        parent = n.parent();
    }
    call
}

/// The links are candidate call sites, not proof of runtime name resolution.
pub(crate) fn links(primary: &Value, related: &[Value]) -> Vec<String> {
    let pages: Vec<_> = std::iter::once(primary)
        .chain(related)
        .filter_map(page)
        .collect();
    let mut result = vec![];
    for caller in &pages {
        let mut names = BTreeMap::new();
        let mut ambiguous = BTreeSet::new();
        for provider in pages.iter().filter(|p| p.path != caller.path) {
            for (name, definition) in bindings(caller, provider) {
                if names.insert(name.clone(), definition).is_some() {
                    ambiguous.insert(name);
                }
            }
        }
        if names.is_empty() {
            continue;
        }
        let mut c = caller.tree.walk();
        let mut seen = BTreeSet::new();
        let mut instances = BTreeMap::new();
        loop {
            let n = c.node();
            // Resolve only straight-line local assignments inside the same block.
            if n.kind() == "assignment" && !n.has_error() {
                if let (Some(block), Some(left), Some(right)) = (
                    n.parent().and_then(|p| p.parent()),
                    n.child_by_field_name("left"),
                    n.child_by_field_name("right"),
                ) {
                    if left.kind() == "identifier" {
                        let key = (block.id(), &caller.source[left.byte_range()]);
                        instances.remove(&key);
                        if let Some(f) = right
                            .child_by_field_name("function")
                            .filter(|_| right.kind() == "call")
                        {
                            let receiver = &caller.source[f.byte_range()];
                            if names.contains_key(receiver) && !ambiguous.contains(receiver) {
                                instances.insert(key, receiver);
                            }
                        }
                    }
                }
            }
            if matches!(n.kind(), "call" | "call_expression") && !n.has_error() {
                if let Some(f) = n.child_by_field_name("function") {
                    let name = &caller.source[f.byte_range()];
                    let resolved = name.split_once('.').and_then(|(receiver, method)| {
                        let mut node = f.parent()?;
                        while !matches!(node.kind(), "block" | "module") {
                            if matches!(
                                node.kind(),
                                "lambda" | "list_comprehension" | "generator_expression"
                            ) {
                                return None;
                            }
                            node = node.parent()?;
                        }
                        instances
                            .get(&(node.id(), receiver))
                            .map(|class| format!("{class}.{method}"))
                    });
                    let target = resolved.as_deref().unwrap_or(name);
                    // A resolved local receiver is bound by its constructor assignment.
                    // Check the imported class alias for shadowing, since checking the
                    // local variable would reject that very assignment.
                    if let Some(def) = names.get(target).filter(|_| {
                        !ambiguous.contains(target) && !shadowed(n, caller.source, target)
                    }) {
                        let sample = example(n, caller.source);
                        if seen.insert((name, sample.start_byte())) {
                            let row = format!(
                                "{def} <- {}:{} {}",
                                caller.path,
                                n.start_position().row + caller.first,
                                brief(&caller.source[sample.byte_range()], 116)
                            );
                            result.push(brief(&row, 230));
                            if result.len() == 3 {
                                return result;
                            }
                        }
                    }
                }
            }
            if c.goto_first_child() {
                continue;
            }
            while !c.goto_next_sibling() {
                if !c.goto_parent() {
                    break;
                }
            }
            if c.node().parent().is_none() {
                break;
            }
        }
    }
    result
}

pub(crate) fn shadowed(call: Node<'_>, source: &str, name: &str) -> bool {
    let root = name.split('.').next().unwrap_or(name);
    let mut cursor = call.parent();
    while let Some(n) = cursor {
        if let Some(params) = n
            .child_by_field_name("parameters")
            .or_else(|| n.child_by_field_name("parameter"))
        {
            if source[params.byte_range()]
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|s| s == root)
            {
                return true;
            }
        }
        if matches!(n.kind(), "block" | "statement_block" | "module" | "program") {
            let mut c = n.walk();
            for stmt in n
                .named_children(&mut c)
                .take_while(|s| s.start_byte() < call.start_byte())
            {
                let item = if matches!(
                    stmt.kind(),
                    "lexical_declaration" | "variable_declaration" | "expression_statement"
                ) {
                    stmt.named_child(0).unwrap_or(stmt)
                } else {
                    stmt
                };
                if matches!(
                    item.kind(),
                    "assignment"
                        | "assignment_expression"
                        | "variable_declarator"
                        | "function_definition"
                        | "function_declaration"
                ) && item
                    .child_by_field_name("left")
                    .or_else(|| item.child_by_field_name("name"))
                    .is_some_and(|id| &source[id.byte_range()] == root)
                {
                    return true;
                }
            }
        }
        cursor = n.parent();
    }
    false
}
