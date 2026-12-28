//! Small, deterministic probes for edited Python expressions. No shell or generated imports.
use regex::Regex;
use std::sync::LazyLock;
use tree_sitter::Parser;

// Count syntax nodes visited, including punctuation, across each bounded walk.
const MAX_PYTHON_NODES: usize = 100_000;

pub struct Probe {
    pub name: &'static str,
    pub line: usize,
    pub source: String,
    pub advice: &'static str,
}

/// Perturb one changed Python expression at a time. These are sensitivity
/// checks against existing assertions, never inferred requirements.
#[cfg(test)]
fn boundaries(path: &str, before: &str, source: &str) -> Vec<Probe> {
    contract_probes(path, before, source, 8)
        .into_iter()
        .filter(|p| p.name == "boundary")
        .collect()
}
fn changed_lines(before: &str, source: &str) -> Vec<bool> {
    let mut result = vec![false; source.lines().count() + 1];
    let diff = similar::TextDiff::configure()
        .timeout(std::time::Duration::from_millis(200))
        .diff_lines(before, source);
    for op in diff.ops() {
        if op.tag() != similar::DiffTag::Equal {
            for i in op.new_range() {
                if let Some(v) = result.get_mut(i) {
                    *v = true;
                }
            }
        }
    }
    result
}
pub(crate) fn contract_probes(path: &str, before: &str, source: &str, budget: usize) -> Vec<Probe> {
    if budget == 0 {
        return vec![];
    }
    let Some(lang) = crate::repair::language(path) else {
        return vec![];
    };

    if before.len().max(source.len()) > 512 * 1024 {
        return vec![];
    }
    let Some(tree) = crate::grammar::parse_bounded(lang, source, std::time::Instant::now()) else {
        return vec![];
    };
    if tree.root_node().has_error() {
        return vec![];
    }
    let mut result = vec![];
    let changed = changed_lines(before, source);
    let mut cursor = tree.walk();
    for _ in 0..MAX_PYTHON_NODES {
        let n = cursor.node();
        let line = n.start_position().row + 1;
        let mut add = |name, advice, range: std::ops::Range<usize>, replacement: &str| {
            if source.get(range.clone()) == Some(replacement) {
                return;
            }
            if result.len() >= budget
                || result
                    .iter()
                    .any(|p: &Probe| p.name == name && p.line == line)
            {
                return;
            }
            let mut changed = source.to_owned();
            changed.replace_range(range, replacement);
            result.push(Probe {
                name,
                line,
                source: changed,
                advice,
            });
        };
        if changed.get(line - 1) == Some(&true) {
            let kind = n.kind();
            if n.parent().is_some_and(|p| {
                matches!(
                    p.kind(),
                    "binary_expression"
                        | "comparison_operator"
                        | "binary_operator"
                        | "boolean_operator"
                        | "not_operator"
                        | "unary_expression"
                        | "unary_operator"
                        | "logical_expression"
                )
            }) {
                let mutation = match kind {
                    ">" => Some(("boundary", ">=")),
                    ">=" => Some(("boundary", ">")),
                    "<" => Some(("boundary", "<=")),
                    "<=" => Some(("boundary", "<")),
                    "==" => Some(("equality", "!=")),
                    "!=" => Some(("equality", "==")),
                    "===" => Some(("equality", "!==")),
                    "!==" => Some(("equality", "===")),
                    "+" => Some(("arithmetic", "-")),
                    "-" if n.parent().is_some_and(|p| p.child_count() >= 3) => {
                        Some(("arithmetic", "+"))
                    }
                    "and" => Some(("boolean", "or")),
                    "or" => Some(("boolean", "and")),
                    "&&" => Some(("boolean", "||")),
                    "||" => Some(("boolean", "&&")),
                    "!" | "not" => Some(("negation", "")),
                    _ => None,
                };
                if let Some((name, to)) = mutation {
                    add(
                        name,
                        "Exercise both branches and exact boundary values.",
                        n.byte_range(),
                        to,
                    );
                }
            }
            if lang != "python"
                && matches!(
                    kind,
                    "true"
                        | "false"
                        | "boolean_literal"
                        | "integer_literal"
                        | "decimal_integer_literal"
                        | "int_literal"
                        | "number"
                )
                && n.parent().is_some_and(|p| {
                    matches!(
                        p.kind(),
                        "block"
                            | "expression_list"
                            | "return_statement"
                            | "return_expression"
                            | "arrow_function"
                    )
                })
            {
                let expr = &source[n.byte_range()];
                let to = match expr {
                    "true" => "false",
                    "false" => "true",
                    "0" => "1",
                    _ if expr.bytes().all(|b| b.is_ascii_digit()) => "0",
                    _ => "",
                };
                if !to.is_empty() {
                    add("return", "Assert the returned value.", n.byte_range(), to);
                }
            }
            if matches!(kind, "if_statement" | "if_expression") {
                if let Some(cond) = n
                    .child_by_field_name("condition")
                    .filter(|c| c.byte_range().len() < 1024 && c.kind() != "let_condition")
                {
                    let expr = &source[cond.byte_range()];
                    let flip = if lang == "python" {
                        format!("not ({expr})")
                    } else {
                        format!("(!({expr}))")
                    };
                    add(
                        "guard",
                        "Check both outcomes of the guard.",
                        cond.byte_range(),
                        &flip,
                    );
                }
            }
            if matches!(kind, "return_statement" | "return_expression") {
                if let Some(value) = n.named_child(0) {
                    let expr = &source[value.byte_range()];
                    let to = match expr {
                        "true" => "false",
                        "false" => "true",
                        "True" => "False",
                        "False" => "True",
                        "0" => "1",
                        _ if expr.bytes().all(|b| b.is_ascii_digit()) => "0",
                        _ if lang == "python" => "None",
                        _ if matches!(lang, "javascript" | "typescript" | "tsx") => "undefined",
                        _ => "",
                    };
                    if !to.is_empty() && to != expr {
                        add(
                            "return",
                            "Assert the returned value.",
                            value.byte_range(),
                            to,
                        );
                    }
                }
            }
        }
        if lang == "python"
            && matches!(
                n.kind(),
                "comparison_operator"
                    | "raise_statement"
                    | "call"
                    | "assignment"
                    | "augmented_assignment"
                    | "delete_statement"
            )
            && n.byte_range().len() <= 1024
            && changed
                .get(line - 1..=n.end_position().row)
                .is_some_and(|lines| lines.contains(&true))
        {
            let drop_write =
                "Compare the next operation after a successful write and after a rejection.";
            let order = "Use out-of-order values and ties. Check the returned item and the remaining sequence.";
            let standalone = n
                .parent()
                .is_some_and(|p| p.kind() == "expression_statement");
            if n.kind() == "delete_statement"
                || (standalone
                    && n.child_by_field_name("left")
                        .is_some_and(|lhs| matches!(lhs.kind(), "attribute" | "subscript")))
            {
                add("state_transition", drop_write, n.byte_range(), "pass");
            } else if n.kind() == "raise_statement" {
                if let Some(args) = n
                    .named_child(0)
                    .filter(|c| c.kind() == "call")
                    .and_then(|v| v.child_by_field_name("arguments"))
                    .filter(|a| a.named_child_count() == 1)
                {
                    add(
                        "exception_payload",
                        "Assert the exception arguments and unchanged state.",
                        args.byte_range(),
                        "()",
                    );
                }
            } else if n.kind() == "call" {
                if let Some(f) = n
                    .child_by_field_name("function")
                    .filter(|f| f.kind() == "identifier")
                {
                    match &source[f.byte_range()] {
                        "sorted" => add(
                            "order",
                            order,
                            n.byte_range(),
                            &format!("{}[::-1]", &source[n.byte_range()]),
                        ),
                        "min" | "max" => add(
                            "order",
                            order,
                            f.byte_range(),
                            if &source[f.byte_range()] == "min" {
                                "max"
                            } else {
                                "min"
                            },
                        ),
                        _ => {}
                    }
                }
                if let Some(attr) = n
                    .child_by_field_name("function")
                    .filter(|v| v.kind() == "attribute")
                {
                    let method = attr
                        .child_by_field_name("attribute")
                        .map(|v| &source[v.byte_range()]);
                    let args = n
                        .child_by_field_name("arguments")
                        .map(|v| &source[v.byte_range()]);
                    if args == Some("()")
                        && matches!(method, Some("strip" | "lower" | "casefold" | "upper"))
                    {
                        if let Some(object) = attr.child_by_field_name("object") {
                            add("normalization","Test whitespace, case variants and displayed values independently.",n.byte_range(),&source[object.byte_range()]);
                        }
                    }
                    if method == Some("pop") && matches!(args, Some("()" | "(0)" | "(-1)")) {
                        add(
                            "order",
                            "Use distinct elements and check which item is removed.",
                            n.byte_range(),
                            &format!(
                                "{}{}",
                                &source[attr.byte_range()],
                                if args == Some("(0)") { "(-1)" } else { "(0)" }
                            ),
                        );
                    }
                    if standalone {
                        match method {
                            Some("append") => {
                                if let (Some(obj), Some(arg)) = (
                                    attr.child_by_field_name("object"),
                                    n.child_by_field_name("arguments")
                                        .filter(|a| a.named_child_count() == 1)
                                        .and_then(|a| a.named_child(0))
                                        .filter(|a| {
                                            !matches!(
                                                a.kind(),
                                                "keyword_argument"
                                                    | "list_splat"
                                                    | "dictionary_splat"
                                                    | "generator_expression"
                                            )
                                        }),
                                ) {
                                    add(
                                        "order",
                                        order,
                                        n.byte_range(),
                                        &format!(
                                            "{}.insert(0, {})",
                                            &source[obj.byte_range()],
                                            &source[arg.byte_range()]
                                        ),
                                    );
                                }
                                add("state_transition", drop_write, n.byte_range(), "pass");
                            }
                            Some("sort" | "reverse") => add("order", order, n.byte_range(), "pass"),
                            Some(
                                "clear" | "remove" | "extend" | "insert" | "add" | "update"
                                | "discard" | "appendleft" | "popleft" | "pop",
                            ) => add("state_transition", drop_write, n.byte_range(), "pass"),
                            _ => {}
                        }
                    }
                }
            }
        }
        if result.len() >= budget {
            break;
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return prioritize_contracts(result);
            }
        }
    }
    prioritize_contracts(result)
}

fn prioritize_contracts(mut probes: Vec<Probe>) -> Vec<Probe> {
    probes.sort_by_key(|probe| !matches!(probe.name, "order" | "state_transition"));

    probes
}

// Move ordering before the transformation without evaluating the input twice.
// Only handle a simple pair comprehension and an immediately following sort.
fn transformed_order(n: tree_sitter::Node<'_>, source: &str) -> Option<Probe> {
    let left = n.child_by_field_name("left")?;
    let right = n.child_by_field_name("right")?;
    if left.kind() != "identifier"
        || !matches!(right.kind(), "list_comprehension" | "generator_expression")
    {
        return None;
    }
    let name = &source[left.byte_range()];
    let body = right.child_by_field_name("body")?;
    let transform = &source[body.byte_range()];
    if body.kind() != "tuple"
        || transform.matches("quote(").count() != 2
        || right.named_child_count() != 2
    {
        return None;
    }
    let iter = right.named_child(1)?.child_by_field_name("right")?;
    if iter.kind() != "identifier" {
        return None;
    }
    let stmt = n.parent()?.next_named_sibling()?;
    let next = &source[stmt.byte_range()];
    let mut changed = source.to_owned();
    let sorted = format!("sorted({name})");
    // An explicit identity key has the same order as sorting the pairs directly.
    static IDENTITY: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
        r"^\.sort\(\s*key\s*=\s*lambda\s+(\w+)\s*:\s*\(\s*(\w+)\[0\]\s*,\s*(\w+)\[1\]\s*\)\s*\)$"
    ).ok()
    });
    let identity_pattern = IDENTITY.as_ref()?;
    let pair_key = next
        .strip_prefix(name)
        .and_then(|s| identity_pattern.captures(s))
        .is_some_and(|m| m[1] == m[2] && m[1] == m[3]);
    if stmt.kind() == "expression_statement" && (next == format!("{name}.sort()") || pair_key) {
        changed.replace_range(stmt.byte_range(), "pass");
    } else if stmt.kind() == "return_statement" && next.matches(&sorted).count() == 1 {
        changed.replace_range(stmt.byte_range(), &next.replace(&sorted, name));
    } else {
        return None;
    }
    changed.replace_range(
        iter.byte_range(),
        &format!("sorted({})", &source[iter.byte_range()]),
    );
    Some(Probe {
        name: "order_before_encoding",
        line: n.start_position().row + 1,
        source: changed,
        advice: crate::repair_guidance::ordering_example(),
    })
}

// Exercise both sides of an asymmetric cap. This probes test sensitivity,
// without assuming the product requires a cap on both paths.
fn fallback_limit(n: tree_sitter::Node<'_>, source: &str) -> Option<Probe> {
    let arg = n.named_child(0)?;
    let block = n.parent()?;
    let func = block.parent()?;
    if func.kind() != "function_definition" || n.next_named_sibling().is_some() {
        return None;
    }
    let f = &source[func.byte_range()];
    let params = &source[func.child_by_field_name("parameters")?.byte_range()];
    static LIMIT: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"\bmin\(\s*([^,\n]+),\s*(\w+)\s*\)").ok());
    let limit_pattern = LIMIT.as_ref()?;
    let param = |v: &str| {
        params
            .trim_matches(['(', ')'])
            .split(',')
            .any(|x| x.split([':', '=']).next().unwrap_or("").trim() == v)
    };
    let expr = &source[arg.byte_range()];
    let cap = limit_pattern.captures(f)?.get(2)?.as_str();
    if !param(cap) || !f.contains("int(") || !(f.contains(".isdecimal(") || f.contains(".isdigit("))
    {
        return None;
    }
    let replacement = if arg.kind() == "identifier" && param(expr) && expr != cap {
        format!("min({expr}, {cap})")
    } else if arg.kind() == "call" {
        let m = limit_pattern.captures(expr)?;
        if m.get(0)?.as_str() != expr || !param(m[1].trim()) || &m[2] != cap || m[1].trim() == cap {
            return None;
        }
        m[1].trim().to_owned()
    } else {
        return None;
    };
    let mut changed = source.to_owned();
    changed.replace_range(arg.byte_range(), &replacement);
    Some(Probe{name:"fallback_limit",line:n.start_position().row+1,source:changed,
        advice:"Assert the fallback with an invalid input and a default above the cap. Check the required behavior on both paths."})
}

// Multi-key ordering can accidentally appear correct if all fields increase together.
pub fn probes(before: &str, source: &str) -> Vec<Probe> {
    let mut parser = Parser::new();
    if source.len() > 512 * 1024
        || parser
            .set_language(&tree_sitter_python::LANGUAGE.into())
            .is_err()
    {
        return vec![];
    }
    let Some(tree) = parser.parse(source, None) else {
        return vec![];
    };
    if tree.root_node().has_error() {
        return vec![];
    }
    static KEY: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?m)^\s*(\w+)\s*=\s*(?:operator\.)?itemgetter\s*\([^)\n]*,").ok()
    });
    let Some(key_pattern) = KEY.as_ref() else {
        return Default::default();
    };
    static INSERT: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"(?i)\bINSERT\s+INTO\b").ok());
    let Some(insert_pattern) = INSERT.as_ref() else {
        return Default::default();
    };
    static TARGET: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"(?i)\bON\s+CONFLICT\s*\([^()]+\)\s+DO\s+NOTHING\b").ok());
    let Some(target_pattern) = TARGET.as_ref() else {
        return Default::default();
    };
    let keys: Vec<_> = key_pattern
        .captures_iter(source)
        .filter_map(|c| c.get(1).map(|v| v.as_str()))
        .collect();
    let mut probes = vec![];
    let changed_rows = changed_lines(before, source);
    let mut cur = tree.walk();
    for _ in 0..MAX_PYTHON_NODES {
        let n = cur.node();
        if probes.len() >= 4 {
            break;
        }
        let line = n.start_position().row + 1;
        let expr = &source[n.byte_range()];
        if n.kind() == "assignment"
            && changed_rows
                .get(line - 1..=n.end_position().row)
                .is_some_and(|rows| rows.contains(&true))
        {
            if let Some(probe) = transformed_order(n, source) {
                probes.push(probe);
            }
        } else if n.kind() == "return_statement"
            && n.parent().and_then(|b| b.parent()).is_some_and(|f| {
                f.kind() == "function_definition"
                    && changed_rows
                        .get(f.start_position().row..=f.end_position().row)
                        .is_some_and(|rows| rows.contains(&true))
            })
        {
            if let Some(probe) = fallback_limit(n, source) {
                probes.push(probe);
            }
        }
        if n.kind() == "comparison_operator"
            && n.child_count() == 3
            && changed_rows
                .get(line - 1..=n.end_position().row)
                .is_some_and(|rows| rows.contains(&true))
        {
            let (Some(lhs), Some(op), Some(rhs)) = (n.child(0), n.child(1), n.child(2)) else {
                break;
            };
            let left = &source[lhs.byte_range()];
            let right = &source[rhs.byte_range()];
            // A surrounding aggregate can mask a missing filter. Make the
            // equality case observable without changing loop termination.
            if op.kind() == "=="
                && lhs.kind() == "identifier"
                && rhs.kind() == "identifier"
                && left != right
            {
                if let Some(branch) = n.parent().filter(|p| {
                    p.kind() == "if_statement"
                        && p.child_by_field_name("alternative").is_none()
                        && p.child_by_field_name("consequence")
                            .is_some_and(|b| source[b.byte_range()].trim() == "continue")
                }) {
                    if branch
                        .parent()
                        .and_then(|b| b.parent())
                        .is_some_and(|p| p.kind() == "for_statement")
                    {
                        let mut changed = source.to_owned();
                        changed.replace_range(n.byte_range(), "False");
                        probes.push(Probe{name:"skipped_equal_pair",line,source:changed,
                            advice:"Test equal values in isolation, outside any larger item that could mask a skipped filter."});
                    }
                }
            }
            let named_key = lhs.kind() == "call"
                && lhs
                    .child_by_field_name("function")
                    .is_some_and(|f| keys.contains(&&source[f.byte_range()]));
            if matches!(op.kind(), "<" | ">" | "<=" | ">=")
                && (named_key || lhs.kind() == "tuple" && lhs.named_child_count() > 1)
            {
                let operator = op.kind();
                let mut changed = source.to_owned();
                changed.replace_range(
                    n.byte_range(),
                    &format!("({left})[-1] {operator} ({right})[-1]"),
                );
                probes.push(Probe{name:"secondary_key_only",line,source:changed,advice:"Make primary and secondary fields disagree. Assert which records cross the boundary."});
                let mut changed = source.to_owned();
                let flipped = match operator {
                    ">" => ">=",
                    "<" => "<=",
                    ">=" => ">",
                    _ => "<",
                };
                changed.replace_range(op.byte_range(), flipped);
                probes.push(Probe {
                    name: "inclusive_boundary",
                    line,
                    source: changed,
                    advice: "Add a case exactly on the boundary.",
                });
            }
        }
        // A conditional return followed by a rethrow must not swallow every other error.
        if n.kind() == "except_clause"
            && changed_rows
                .get(line - 1..=n.end_position().row)
                .is_some_and(|rows| rows.contains(&true))
        {
            if let Some(block) = n.named_child(n.named_child_count().saturating_sub(1) as u32) {
                if let Some(last) =
                    block.named_child(block.named_child_count().saturating_sub(1) as u32)
                {
                    if last.kind() == "raise_statement"
                        && source[last.byte_range()].trim() == "raise"
                    {
                        let mut changed = source.to_owned();
                        changed.replace_range(last.byte_range(), "return False");
                        probes.push(Probe{name:"swallowed_exception",line,source:changed,advice:"Trigger a different error in the same handler and assert that it propagates."});
                    }
                }
            }
        }
        if matches!(n.kind(), "string" | "concatenated_string")
            && n.parent().is_none_or(|p| p.kind() != "concatenated_string")
            && expr.len() <= 16384
            && target_pattern.is_match(expr)
            && insert_pattern.is_match(expr)
            && changed_rows
                .get(line - 1..=n.end_position().row)
                .is_some_and(|rows| rows.contains(&true))
            && (source.contains("sqlite") || source.contains(".rowcount"))
        {
            let query = target_pattern.replace(expr, "");
            let changed = insert_pattern.replace(&query, "INSERT OR IGNORE INTO");
            let mut mutated = source.to_owned();
            mutated.replace_range(n.byte_range(), &changed);
            probes.push(Probe{name:"broad_conflict_suppression",line,source:mutated,advice:"Call the changed production function inside assertRaises using fresh keys and an invalid required field. Direct SQL bypasses this mutation."});
        }
        if cur.goto_first_child() {
            continue;
        }
        while !cur.goto_next_sibling() {
            if !cur.goto_parent() {
                return probes;
            }
        }
    }
    probes
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transformed_order_and_fallback_controls() {
        let code="def build(items):\n    data = [(quote(a), quote(b)) for a,b in items]\n    data.sort()\n    return data\n";
        let result = probes("", code);
        assert_eq!(result.len(), 1);
        assert!(result[0].source.contains("in sorted(items)"));
        assert!(!result[0].source.contains("data.sort()"));
        let with_key = code.replace("sort()", "sort(key=lambda pair: (pair[0], pair[1]))");
        assert_eq!(probes("", &with_key).len(), 1);
        assert!(probes("", &with_key.replace("pair[0]", "pair[1]")).is_empty());
        assert!(probes(code, code).is_empty());
        assert!(probes("", &code.replace("quote", "str")).is_empty());
        let code="def parse(s, fallback, cap):\n    if s.isdigit(): return min(int(s), cap)\n    return fallback\n";
        let capped = probes("", code);
        assert_eq!(capped.len(), 1);
        assert!(capped[0].source.ends_with("return min(fallback, cap)\n"));
        assert_eq!(probes("", &capped[0].source)[0].source, code);
        assert!(probes(code, code).is_empty());
    }
    #[test]
    fn equality_filter_requires_an_isolated_example() {
        let code="for left, right in rows:\n    if left == right:\n        continue\n    keep(left,right)\n";
        let p = probes("", code);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].source, code.replace("left == right", "False"));
        assert!(probes(code, code).is_empty());
        assert!(probes(
            "",
            &code.replace("for left, right in rows", "while running")
        )
        .is_empty());
        assert!(probes("", &code.replace("continue", "break")).is_empty());
    }
    #[test]
    fn native_changes_target_expressions_only() {
        for (path, source) in [
            ("x.js", "export function fits(x){return x <= 4;}"),
            (
                "x.go",
                "package demo\nfunc fits(x int) bool {return x <= 4}",
            ),
            ("x.rs", "fn fits(x:i32)->bool {x <= 4}"),
            ("X.java", "class X { boolean fits(int x){return x <= 4;} }"),
        ] {
            let changes = boundaries(path, "", source);
            assert_eq!(changes.len(), 1, "{path}");
            assert_eq!(changes[0].source, source.replace("<=", "<"));
            assert!(boundaries(path, source, source).is_empty());
        }
        assert!(boundaries("x.js", "", "const s='x < 4';").is_empty());
    }
    #[test]
    fn changed_order_predicates_and_targeted_conflicts_only() {
        let source = "def select(item, pivot):\n    return (item.date,item.code) > pivot\n";
        let mutations = probes("", source);
        assert_eq!(mutations.len(), 2);
        assert!(mutations[0].source.contains("[-1] > (pivot)[-1]"));
        assert!(probes(source, source).is_empty());
        assert!(probes("", "def ok(s): return '(x, y) > z'").is_empty());
        let sql="import sqlite3\nsql = ('INSERT INTO events VALUES (?,?) ' 'ON CONFLICT(id) DO NOTHING')\n";
        let changes = probes("", sql);
        assert_eq!(changes.len(), 1);
        assert!(changes[0].source.contains("INSERT OR IGNORE INTO"));
        assert!(!changes[0].source.contains("DO NOTHING"));
        let h="def parse(x):\n    try: return int(x)\n    except ValueError:\n        if not x: return False\n        raise\n";
        assert_eq!(probes("", h)[0].name, "swallowed_exception");
    }
}
