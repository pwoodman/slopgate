//! Read-only symbol navigation and explainable per-definition maintainability.
use super::*;
use crate::engine::clip;

fn function(kind: &str) -> bool {
    matches!(
        kind,
        "function_definition"
            | "function_declaration"
            | "generator_function_declaration"
            | "method_definition"
            | "method_declaration"
            | "function_item"
            | "arrow_function"
            | "function_expression"
            | "closure_expression"
            | "func_literal"
            | "lambda_expression"
            | "constructor_declaration"
    )
}

fn branch(kind: &str) -> bool {
    matches!(
        kind,
        "if_statement"
            | "if_expression"
            | "elif_clause"
            | "for_statement"
            | "for_expression"
            | "for_in_statement"
            | "enhanced_for_statement"
            | "while_statement"
            | "while_expression"
            | "do_statement"
            | "loop_expression"
            | "match_arm"
            | "case_clause"
            | "case_statement"
            | "switch_case"
            | "switch_block_statement_group"
            | "catch_clause"
            | "except_clause"
            | "conditional_expression"
            | "ternary_expression"
            | "expression_case"
            | "type_case"
            | "for_in_clause"
    )
}

fn callee<'a>(n: Node<'a>) -> Option<Node<'a>> {
    match n.kind() {
        "method_invocation" => n.child_by_field_name("name"),
        "call" | "call_expression" | "new_expression" | "object_creation_expression" => n
            .child_by_field_name("function")
            .or_else(|| n.child_by_field_name("constructor"))
            .or_else(|| n.child_by_field_name("type")),
        _ => None,
    }
}

fn leaf<'a>(f: Node<'_>, src: &'a str) -> Option<&'a str> {
    let name = ["attribute", "property", "field", "name"]
        .into_iter()
        .find_map(|field| f.child_by_field_name(field))
        .unwrap_or(f);
    if !matches!(
        name.kind(),
        "identifier" | "field_identifier" | "property_identifier" | "type_identifier"
    ) {
        return None;
    }
    src.get(name.byte_range())
}

pub(super) fn call_names<'a>(root: Node<'_>, src: &'a str) -> Result<BTreeSet<&'a str>> {
    let mut names = BTreeSet::new();
    walk(root, |n| {
        if let Some(key) = callee(n).and_then(|f| leaf(f, src)) {
            names.insert(key);
        }
        Ok(())
    })?;
    Ok(names)
}

pub(super) fn health(node: Node<'_>, src: &str) -> Value {
    let lines = node.end_position().row - node.start_position().row + 1;
    let params = node.child_by_field_name("parameters").map_or(0, |p| {
        let mut c = p.walk();
        p.named_children(&mut c)
            .filter(|n| n.kind() != "comment")
            .count()
    });
    let (mut decisions, mut depth, mut deepest, mut exits, mut boolean, mut silent) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let mut flags = Vec::new();
    let mut cursor = node.walk();
    loop {
        let n = cursor.node();
        // Account for nested functions separately and never descend into their bodies.
        if n == node || !function(n.kind()) {
            if branch(n.kind()) {
                decisions += 1;
                depth += 1;
                deepest = deepest.max(depth);
            }
            match n.kind() {
                "return_statement" | "return_expression" | "raise_statement"
                | "throw_statement" => exits += 1,
                "and" | "or" | "&&" | "||" => boolean += 1,
                "except_clause" | "catch_clause" => {
                    let mut children = n.walk();
                    if let Some(body) = n
                        .named_children(&mut children)
                        .find(|b| matches!(b.kind(), "block" | "statement_block"))
                    {
                        let mut inner = body.walk();
                        if body.named_children(&mut inner).all(|b| {
                            matches!(b.kind(), "pass_statement" | "comment" | "empty_statement")
                        }) {
                            silent += 1;
                            if flags.len() < 4 {
                                flags.push(json!({"line":n.start_position().row+1,"review":"Empty exception handler. Check the error contract."}));
                            }
                        }
                    };
                }
                _ => {}
            }
            if flags.len() < 4
                && callee(n).is_some_and(|f| {
                    matches!(
                        &src[f.byte_range()],
                        "eval" | "exec" | "Function" | "os.system"
                    )
                })
            {
                flags.push(json!({"line":n.start_position().row+1,"review":"Dynamic execution. Review input origin and safer alternatives."}));
            }
            if cursor.goto_first_child() {
                continue;
            }
        }
        loop {
            if branch(cursor.node().kind()) {
                depth = depth.saturating_sub(1);
            }
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                let mut deductions = Vec::new();
                let mut penalty = 0;
                for (factor, count, first, second) in [
                    ("lines", lines, 50, 100),
                    ("decisions", decisions, 8, 16),
                    ("nesting", deepest, 3, 5),
                    ("parameters", params, 5, 8),
                    ("exits", exits, 5, 10),
                    ("boolean_operators", boolean, 6, 12),
                    ("silent_handlers", silent, 0, 1),
                ] {
                    let points = usize::from(count > first) + usize::from(count > second);
                    if points > 0 {
                        penalty += points;
                        deductions.push(json!({"factor":factor,"points":points,"value":count,"thresholds":[first,second]}));
                    }
                }
                return json!({"score":10usize.saturating_sub(penalty).max(1),
                    "lines":lines,"decisions":decisions,"nesting":deepest,"parameters":params,
                    "exits":exits,"boolean_operators":boolean,"silent_handlers":silent,
                    "deductions":deductions,"review":flags});
            }
        }
    }
}

pub(super) fn change(
    path: &str,
    symbol: &str,
    old: Node<'_>,
    before: &str,
    new: Node<'_>,
    after: &str,
) -> Value {
    let pre = health(old, before);
    let post = health(new, after);
    json!({"path":path,"symbol":symbol,"before":pre["score"],"after":post["score"],
        "deductions":post["deductions"],"review":post["review"]})
}

fn documentation(node: Node<'_>, src: &str) -> Option<String> {
    let doc = node
        .child_by_field_name("body")
        .and_then(|n| n.named_child(0))
        .filter(|n| n.kind() == "expression_statement")
        .and_then(|n| n.named_child(0))
        .filter(|n| n.kind() == "string")
        .or_else(|| {
            node.prev_named_sibling().filter(|n| {
                n.kind().contains("comment")
                    && n.end_position().row + 1 == node.start_position().row
            })
        })?;
    Some(clip(&src[doc.byte_range()], 440).to_owned())
}

fn source(engine: &Engine, path: &str) -> Result<(String, tree_sitter::Tree)> {
    let src = read(engine, path)?;
    if util::redact(&src) != src {
        return Err(error("Use inspect on redacted files instead."));
    }
    let tree = language(path)
        .ok_or_else(|| error("Unsupported source language."))?
        .tree(&src)?;
    Ok((src, tree))
}

pub(crate) fn probe(
    engine: &Engine,
    path: &str,
    symbol: Option<&str>,
    also: &[String],
    minimum: Option<u64>,
    navigate: bool,
    discover: bool,
) -> Result<Value> {
    let (src, tree) = source(engine, path)?;
    let lang = language(path).ok_or_else(|| error("Unsupported source language."))?;
    let root = tree.root_node();
    let mut out = json!({"path":path,"expected_hash":util::sha256_hex(src.as_bytes()),"language":lang,
        "metric":"slopgate-health-v1","gate_evidence":false,"untrusted_source":true});
    if !navigate {
        let defs = if let Some(name) = symbol {
            vec![(name.to_owned(), unique(root, &src, name)?)]
        } else {
            functions(root, &src)
        };
        if defs.is_empty() {
            return Err(error("No recognized function definitions to score."));
        }
        if defs.len() > 512 {
            return Err(error("More than 512 functions. Select an exact symbol."));
        }
        let mut rows = vec![];
        for (name, node) in defs {
            let mut row = health(node, &src);
            row["symbol"] = json!(name);
            row["line"] = json!(node.start_position().row + 1);
            rows.push(row);
        }
        rows.sort_by_key(|v| v["score"].as_u64());
        out["minimum_score"] = rows[0]["score"].clone();
        out["definitions"] = json!(rows.len());
        if let Some(limit) = minimum {
            out["min_health"] = json!(limit);
            out["below_target"] = json!(rows
                .iter()
                .filter(|r| r["score"].as_u64().is_some_and(|s| s < limit))
                .count());
        }
        out["truncated"] = json!(rows.len() > 8);
        rows.truncate(8);
        out["functions"] = json!(rows);
        return Ok(out);
    }
    let name = symbol.ok_or_else(|| error("Supply the exact symbol, such as Cart.total."))?;
    let def = unique(root, &src, name)?;
    let lookup = name.rsplit('.').next().unwrap_or(name);
    let mut sites = vec![];
    let mut files = vec![];
    let mut calls = Vec::new();
    let mut count = 0;
    let mut call_count = 0;
    let mut seen = BTreeSet::new();
    let mut collect = |file: &str, text: &str, top: Node<'_>, primary: bool| -> Result<()> {
        if !seen.insert(file.replace('\\', "/")) {
            return Err(error("Supply distinct files."));
        }
        files.push(json!({"path":file,"expected_hash":util::sha256_hex(text.as_bytes())}));
        walk(top, |n| {
            let Some(f) = callee(n) else { return Ok(()) };
            let Some(key) = leaf(f, text) else {
                return Ok(());
            };
            if primary && def.byte_range().contains(&n.start_byte()) {
                call_count += 1;
                if calls.len() < 8 {
                    calls.push(json!({"line":n.start_position().row+1,"callee":clip(&text[f.byte_range()],96)}));
                }
            }
            if key != lookup {
                return Ok(());
            }
            count += 1;
            if sites.len() < 12 {
                let mut owner = n.parent();
                let mut example = n;
                while let Some(p) = owner {
                    if function(p.kind()) {
                        break;
                    }
                    if p.kind() == "assert_statement"
                        || p.kind() == "call"
                            && p.child_by_field_name("function").is_some_and(|f| {
                                text[f.byte_range()]
                                    .rsplit('.')
                                    .next()
                                    .is_some_and(|s| s.starts_with("assert"))
                            })
                    {
                        example = p;
                    }
                    owner = p.parent();
                }
                sites.push(json!({"path":file,"line":n.start_position().row+1,
                    "in_function_at":owner.map(|p|p.start_position().row+1),
                    "example":clip(&text[example.byte_range()],150)}));
            }
            Ok(())
        })
    };
    collect(path, &src, root, true)?;
    for other in also {
        let (text, t) = source(engine, other)?;
        collect(other, &text, t.root_node(), false)?;
    }
    let mut partial = false;
    if discover {
        let candidates = engine.caller_candidates(path, also)?;
        let budget = 3usize.saturating_sub(also.len());
        let omitted = candidates.len().saturating_sub(budget);
        let mut added = vec![];
        let mut skipped = 0;
        for (other, via) in candidates.into_iter().take(budget) {
            // Optional files may have changed, contain secrets or fail to parse.
            // Never include their source or diagnostic text on failure.
            let Ok((text, tree)) = source(engine, &other) else {
                skipped += 1;
                continue;
            };
            collect(&other, &text, tree.root_node(), false)?;
            added.push(json!({"path":other,"via":via}));
        }
        partial = omitted > 0 || skipped > 0;
        out["discovery"] = json!({"scanned":added.len(),"files":added,
            "skipped":skipped,"omitted":omitted,
            "scope":"Direct import and test hints only. Use impact for more files."});
    }
    out["symbol"] = json!(name);
    out["signature"] = json!(clip(lang.header(&src, def)?, 280));
    out["lines"] = json!([def.start_position().row + 1, def.end_position().row + 1]);
    out["definition_sha256"] = json!(util::sha256_hex(src[def.byte_range()].as_bytes()));
    out["documentation"] = json!(documentation(def, &src));
    out["health"] = health(def, &src);
    out["calls"] = json!(calls);
    out["calls_total"] = json!(call_count);
    out["truncated"] = json!(partial || call_count > calls.len() || count > sites.len());
    out["possible_callers"] = json!(sites);
    out["caller_matches"] = json!(count);
    out["scanned"] = json!(files);
    out["scope"]=json!("Exact declaration. Caller examples match AST call names only. Check receiver types, imports, overrides and dynamic dispatch. Use impact for dependent files.");
    Ok(out)
}
