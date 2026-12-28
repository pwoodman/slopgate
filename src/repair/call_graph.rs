//! Static Python edges from one already disclosed page. Imports are names only.
//! A consumer joins destinations against definitions in explicitly selected files.
use super::*;
use crate::contracts::{absolute_module, usage::shadowed};

pub(crate) fn extract(page: &Value) -> Value {
    let unavailable = || json!({"edges":[],"partial":true});
    if page["truncated"] == true || page["redacted"] == true {
        return unavailable();
    }
    let (Some(path), Some(src)) = (page["path"].as_str(), page["text"].as_str()) else {
        return unavailable();
    };
    let Ok(tree) = parse(src) else {
        return unavailable();
    };
    let root = tree.root_node();
    let path = path.replace('\\', "/");
    let module = path
        .trim_end_matches(".py")
        .trim_end_matches("/__init__")
        .replace('/', ".");
    let defs = functions(root, src);
    let mut bindings = BTreeMap::new();
    let mut ambiguous = BTreeSet::new();
    let mut partial = false;
    let mut cursor = root.walk();
    for stmt in root.named_children(&mut cursor) {
        if !matches!(stmt.kind(), "import_statement" | "import_from_statement") {
            continue;
        }
        let base = stmt
            .child_by_field_name("module_name")
            .and_then(|id| absolute_module(&path, &src[id.byte_range()]));
        if stmt.kind() == "import_from_statement" && base.is_none() {
            partial = true;
            continue;
        }
        let mut names = stmt.walk();
        for item in stmt.children_by_field_name("name", &mut names) {
            let original = item.child_by_field_name("name").unwrap_or(item);
            let name = &src[original.byte_range()];
            let alias = item.child_by_field_name("alias");
            let mut local = &src[alias.unwrap_or(original).byte_range()];
            let dest = if let Some(base) = &base {
                format!("{base}.{name}")
            } else if alias.is_none() {
                local = name.split('.').next().unwrap_or(name);
                local.to_owned()
            } else {
                name.to_owned()
            };
            if bindings.insert(local, dest).is_some() {
                ambiguous.insert(local);
            }
        }
    }
    let mut edges = vec![];
    let mut seen = BTreeSet::new();
    let mut examined = 0;
    for (owner, def) in &defs {
        let Some(body) = def.child_by_field_name("body") else {
            continue;
        };
        walk(body, |n| {
            if n.kind() != "call" {
                return Ok(());
            }
            examined += 1;
            if examined > 256 || edges.len() >= 64 {
                partial = true;
                return Ok(());
            }
            let mut parent = n.parent();
            while let Some(p) = parent {
                if p == body {
                    break;
                }
                if matches!(
                    p.kind(),
                    "lambda" | "function_definition" | "class_definition"
                ) {
                    return Ok(());
                }
                parent = p.parent();
            }
            let Some(f) = n.child_by_field_name("function") else {
                return Ok(());
            };
            let name = &src[f.byte_range()];
            if name.len() > 128
                || !name
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
            {
                partial = true;
                return Ok(());
            }
            let (head, tail) = name.split_at(name.find('.').unwrap_or(name.len()));
            let destination = if let Some(dest) = bindings.get(head) {
                if ambiguous.contains(head) || shadowed(n, src, name) {
                    partial = true;
                    return Ok(());
                }
                format!("{dest}{tail}")
            } else {
                let local = match (head, owner.rsplit_once('.')) {
                    ("self" | "cls", Some((class, _))) => format!("{class}{tail}"),
                    _ => name.to_owned(),
                };
                if !defs.iter().any(|(symbol, _)| symbol == &local) {
                    return Ok(());
                }
                format!("{module}.{local}")
            };
            let line = n.start_position().row + 1;
            if seen.insert((owner.as_str(), destination.clone(), line)) {
                edges.push(json!({"from":owner,"to":destination,"line":line}));
            }
            Ok(())
        })
        .expect("infallible graph visitor");
    }
    json!({"edges":edges,"partial":partial})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qualified_calls_stay_inside_their_owners() {
        let page = json!({"path":"pkg/api.py","text":"from .fees import total as fee\nimport pkg.tax as tax\ndef wrap(x):\n    return fee(tax.add(x))\ndef test_public():\n    return wrap(2)\ndef shadow(fee):\n    return fee(3)\n"});
        let graph = extract(&page);
        assert_eq!(
            graph["edges"],
            json!([
                {"from":"wrap","to":"pkg.fees.total","line":4},
                {"from":"wrap","to":"pkg.tax.add","line":4},
                {"from":"test_public","to":"pkg.api.wrap","line":6}
            ])
        );
        for flag in ["truncated", "redacted"] {
            let mut blocked = page.clone();
            blocked[flag] = json!(true);
            assert_eq!(extract(&blocked)["edges"], json!([]));
        }
    }
}
