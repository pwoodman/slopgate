//! Compare syntax in one Python definition. These observations never authorize
//! an edit, count as test results, or expose replacement text in a warning.
use super::{util, SymbolEdit};
use crate::engine::clip;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Node;

#[derive(Default)]
struct Behavior<'a> {
    raises: Vec<(&'a str, &'a str)>,
    returns: Vec<&'a str>,
    comparisons: Vec<&'a str>,
    writes: Vec<&'a str>,
    checks: Vec<&'a str>,
    writes_before_check: bool,
    normalizers: Vec<&'a str>,
    stores_key: bool,
    constant_return: bool,
    fields: BTreeSet<&'a str>,
    order: Vec<(&'a str, usize)>,
    write_line: Option<usize>,
    guard_line: Option<usize>,
    mapping_line: Option<usize>,
}

fn attribute<'a>(node: Node<'_>, src: &'a str) -> Option<&'a str> {
    node.child_by_field_name("function")?
        .child_by_field_name("attribute")
        .map(|n| &src[n.byte_range()])
}

fn behavior<'a>(function: Node<'_>, src: &'a str) -> Behavior<'a> {
    let mut result = Behavior::default();
    let Some(body) = function.child_by_field_name("body") else {
        return result;
    };
    // Stay in the edited function. A nested function's returns and raises
    // belong to its own contract, even when its body appears before a guard.
    let mut cursor = body.walk();
    loop {
        let node = cursor.node();
        let text = &src[node.byte_range()];
        let writes = result.writes.len();
        let line = node.start_position().row + 1;
        match node.kind() {
            "dictionary" => {
                result.mapping_line.get_or_insert(line);
            }
            "subscript"
                if node
                    .child_by_field_name("subscript")
                    .is_some_and(|key| key.kind() == "string") =>
            {
                result.mapping_line.get_or_insert(line);
            }
            "raise_statement" => {
                result.guard_line.get_or_insert(line);
                let value = node.named_child(0);
                let ty = value
                    .map(|n| n.child_by_field_name("function").unwrap_or(n))
                    .map_or("", |n| &src[n.byte_range()]);
                result.raises.push((ty, text));
                result.writes_before_check |= !result.writes.is_empty();
            }
            "return_statement" | "yield" => {
                result.returns.push(text);
                result.constant_return = node.kind() == "return_statement"
                    && node.named_child(0).is_none_or(|value| {
                        matches!(
                            value.kind(),
                            "integer" | "float" | "true" | "false" | "none"
                        ) || value.kind() == "string" && !src[value.byte_range()].contains('{')
                    });
            }
            "attribute" => {
                if node
                    .child_by_field_name("object")
                    .is_some_and(|object| &src[object.byte_range()] == "self")
                    && !node
                        .parent()
                        .is_some_and(|p| p.child_by_field_name("function") == Some(node))
                {
                    result.fields.insert(text);
                }
            }
            "comparison_operator" => result.comparisons.push(text),
            "delete_statement" => result.writes.push(text),
            "assignment" | "augmented_assignment" => {
                if let Some(left) = node.child_by_field_name("left") {
                    if matches!(left.kind(), "attribute" | "subscript") {
                        result.writes.push(text);
                    }
                    if let (Some(key), Some(value)) = (
                        left.child_by_field_name("subscript"),
                        node.child_by_field_name("right"),
                    ) {
                        result.stores_key |= key.kind() == "identifier"
                            && src[key.byte_range()] == src[value.byte_range()];
                    }
                }
            }
            "call" => {
                let method = attribute(node, src);
                if matches!(method, Some("get" | "items" | "keys" | "values")) {
                    result.mapping_line.get_or_insert(line);
                }
                if let Some(f) = node.child_by_field_name("function") {
                    let op = method.unwrap_or(&src[f.byte_range()]);
                    if matches!(
                        op,
                        "sort"
                            | "sorted"
                            | "reverse"
                            | "reversed"
                            | "append"
                            | "insert"
                            | "pop"
                            | "popleft"
                            | "appendleft"
                            | "min"
                            | "max"
                            | "enumerate"
                            | "extend"
                            | "remove"
                            | "set"
                            | "popitem"
                    ) {
                        result.order.push((op, line));
                    }
                }
                match method {
                    Some(
                        "append" | "extend" | "insert" | "remove" | "discard" | "add" | "update"
                        | "pop" | "popitem" | "clear" | "sort" | "reverse" | "setdefault"
                        | "popleft" | "appendleft",
                    ) => result.writes.push(text),
                    Some(
                        name @ ("strip" | "lstrip" | "rstrip" | "lower" | "upper" | "casefold"),
                    ) => {
                        result.normalizers.push(name);
                    }
                    _ => {}
                }
                if let Some(f) = node.child_by_field_name("function") {
                    let name = method
                        .unwrap_or(&src[f.byte_range()])
                        .trim_start_matches('_');
                    if name.starts_with("validate") || name.starts_with("check") {
                        result.checks.push(text);
                        result.guard_line.get_or_insert(line);
                        result.writes_before_check |= !result.writes.is_empty();
                    }
                }
            }
            _ => {}
        }
        if result.writes.len() > writes {
            result.write_line.get_or_insert(line);
        }
        if !matches!(
            node.kind(),
            "class_definition" | "function_definition" | "lambda"
        ) && cursor.goto_first_child()
        {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return result;
            }
        }
    }
}

impl Behavior<'_> {
    fn writes_field(&self, field: &str) -> bool {
        self.writes.iter().take(64).any(|write| {
            write
                .trim_start_matches("del ")
                .strip_prefix(field)
                .is_some_and(|tail| tail.starts_with(['[', '.', ' ', '=', '+', '-', '*', '/']))
        })
    }
}

/// Include other users of the same state even if the triggering test never
/// called them. Source locations describe syntax, not an observed execution.
pub(super) fn plan(
    related: &BTreeSet<String>,
    definitions: &BTreeMap<&str, Option<Node<'_>>>,
    src: &str,
    interfaces: Vec<Value>,
) -> Option<Value> {
    let mut shared = BTreeSet::new();
    let mut effects = Vec::new();
    let mut ordered = false;
    let mut stateful = false;
    let mut guards = false;
    let mut mappings = Vec::new();
    let mut terminal = BTreeSet::new();
    let mut subjects = BTreeMap::new();
    for name in related.iter().take(8) {
        let Some(node) = definitions.get(name.as_str()).copied().flatten() else {
            continue;
        };
        let b = behavior(node, src);
        if let Some(line) = b.mapping_line {
            mappings.push(json!({"symbol":clip(name,80),"line":line}));
        }
        for id in std::iter::once(name.as_str()).chain(b.fields.iter().copied()) {
            if id.rsplit('.').next().unwrap_or(id).split('_').any(|w| {
                matches!(
                    w,
                    "close"
                        | "closed"
                        | "finish"
                        | "finished"
                        | "finalize"
                        | "commit"
                        | "abort"
                        | "cancel"
                        | "done"
                        | "end"
                        | "ended"
                        | "complete"
                        | "completed"
                        | "stop"
                        | "stopped"
                        | "exhausted"
                        | "seal"
                        | "sealed"
                        | "eof"
                )
            }) {
                terminal.insert(clip(id, 80));
            }
        }
        if let Some((class, _)) = name.split_once('.') {
            for field in b.fields.iter().take(6) {
                shared.insert((class, *field));
            }
        }
        stateful |= b.write_line.is_some();
        guards |= b.guard_line.is_some();
        ordered |= !b.order.is_empty() || name.ends_with(".__iter__");
        if b.write_line.is_some() || b.guard_line.is_some() || !b.order.is_empty() {
            let mut effect = json!({"symbol":clip(name, 96)});
            if let Some(line) = b.write_line {
                effect["write_line"] = json!(line);
            }
            if let Some(line) = b.guard_line {
                effect["check_or_raise_line"] = json!(line);
            }
            if !b.order.is_empty() {
                effect["order"] = json!(b.order.iter().take(3).collect::<Vec<_>>());
            }
            effects.push(effect);
        }
        subjects.insert(name.as_str(), b);
    }
    if !shared.is_empty() {
        for (name, node) in definitions
            .iter()
            .filter(|(name, _)| {
                name.split_once('.').is_some_and(|(class, method)| {
                    method != "__init__" && shared.iter().any(|(owner, _)| *owner == class)
                })
            })
            .take(64)
        {
            if let Some(n) = node {
                subjects.entry(*name).or_insert_with(|| behavior(*n, src));
            }
        }
    }
    let mut links = vec![];
    for (class, field) in shared {
        let mut writers = vec![];
        let mut readers = vec![];
        for (name, b) in &subjects {
            if !name
                .split_once('.')
                .is_some_and(|(owner, _)| owner == class)
                || !b.fields.contains(field)
                || name.ends_with(".__init__")
            {
                continue;
            }
            let group = if b.writes_field(field) {
                &mut writers
            } else {
                &mut readers
            };
            if group.len() < 4 {
                group.push(clip(name, 96));
            }
        }
        if !writers.is_empty() && writers.len() + readers.len() > 1 {
            links.push(json!({"field":clip(field, 80),"writers":writers,"observers":readers}));
            if links.len() >= 3 {
                break;
            }
        }
    }
    let mut checks = vec![];
    if !mappings.is_empty() {
        checks.push("Trace mapping to object and back, including nested and absent values. Test round trips and input independence. Use existing constructors.");
    }
    if !terminal.is_empty() {
        checks.push("Check the last legal operation, completion, repeated completion and the next read/write. Verify rejection leaves every participant unchanged.");
    }
    if !interfaces.is_empty() {
        checks.push("Match the producer's return shape to the consumer. Coordinate both definitions and validate before either mutates state.");
    }
    if !links.is_empty() || stateful {
        checks.push(if guards {
            "Compare two successful calls with success, rejection, success. Check the next result and retained state."
        } else {
            "Trace successive calls on one instance or input. Compare the next result and retained state after each step."
        });
    }
    if ordered {
        checks.push("Use distinct inputs out of order and equal keys. Check selection, tie policy and remaining order separately.");
    }
    if related.len() > 1 && !checks.is_empty() {
        checks.push("Check helper output against its caller's assumptions. Submit only changed definitions together.");
    }
    if checks.is_empty() {
        return None;
    }
    let mut result = json!({"shared_state":links,"effects":effects,"checks":checks});
    if !interfaces.is_empty() {
        result["interfaces"] = json!(interfaces);
    }
    if !mappings.is_empty() {
        result["mapping_sites"] = json!(mappings);
    }
    if !terminal.is_empty() {
        result["terminal_candidates"] = json!(terminal.into_iter().take(4).collect::<Vec<_>>());
    }
    Some(result)
}

/// Connect a public observer to earlier calls that can change the same field.
/// Limit analysis to named local methods, without inferring arbitrary receiver types.
pub(super) fn writers(
    names: &BTreeSet<String>,
    definitions: &BTreeMap<&str, Option<Node<'_>>>,
    src: &str,
) -> BTreeMap<String, BTreeSet<String>> {
    let methods: Vec<_> = names
        .iter()
        .filter_map(|name| {
            let (class, method) = name.split_once('.')?;
            if method == "__init__" {
                return None;
            }
            let node = definitions.get(name.as_str()).copied().flatten()?;
            Some((name, class, behavior(node, src)))
        })
        .collect();
    let mut result = BTreeMap::<String, BTreeSet<String>>::new();
    for (reader, class, observed) in &methods {
        for (writer, owner, changes) in &methods {
            if reader == writer || class != owner {
                continue;
            }
            if observed
                .fields
                .intersection(&changes.fields)
                .take(32)
                .any(|field| changes.writes_field(field))
            {
                result
                    .entry(reader.to_string())
                    .or_default()
                    .insert(writer.to_string());
            }
        }
    }
    result
}

pub(super) fn risks(
    old: Node<'_>,
    src: &str,
    new: Node<'_>,
    replacement: &str,
    edit: &SymbolEdit,
) -> Vec<Value> {
    let before = behavior(old, src);
    let after = behavior(new, replacement);
    let mut rows = Vec::new();
    let mut warn = |kind: &str, check: &str| {
        rows.push(json!({
            "path":clip(&util::redact(&edit.path), 120),
            "symbol":clip(&util::redact(&edit.symbol), 120),
            "line":old.start_position().row + 1, "kind":kind, "check":check
        }));
    };
    if after.stores_key && !before.stores_key {
        warn(
            "stored_key",
            "A lookup key is also stored as the value. Check original spelling and display order.",
        );
    }
    if after.writes_before_check && !before.writes_before_check {
        warn(
            "mutation_order",
            "A write now precedes a check or raise. Verify failure leaves state intact.",
        );
    }
    if !before.checks.is_empty() && after.checks.is_empty() {
        warn(
            "validation",
            "A validation call disappeared. Check invalid inputs and state after rejection.",
        );
    }
    if before
        .raises
        .iter()
        .map(|r| r.0)
        .ne(after.raises.iter().map(|r| r.0))
    {
        warn(
            "exception_type",
            "Explicit raises changed. Check exception types, priority and arguments.",
        );
    } else if before.raises != after.raises {
        warn(
            "exception_payload",
            "A raise expression changed. Compare exact exception.args and message.",
        );
    }
    if !before.returns.is_empty() && after.returns.is_empty() {
        warn(
            "missing_return",
            "An explicit return or yield disappeared. Verify the caller still gets a result.",
        );
    } else if after.returns.len() == 1 && after.constant_return && before.returns != after.returns {
        warn(
            "constant_return",
            "The only explicit return is a literal or None. Recheck distinct inputs.",
        );
    }
    if before.normalizers != after.normalizers {
        warn("normalization", "Normalization changed. Check lookup, returned spelling and exception arguments separately.");
    }
    if before.comparisons != after.comparisons {
        warn(
            "boundary",
            "Comparison changed. Check values below, at and above the boundary.",
        );
    }
    if before
        .order
        .iter()
        .map(|p| p.0)
        .ne(after.order.iter().map(|p| p.0))
    {
        warn("ordering", "Order-sensitive operations changed. Check ties, repeated removals and the order left behind.");
    }
    if before.writes != after.writes {
        warn(
            "state",
            "Mutation changed. Check retained values, order and state on failure.",
        );
    }
    if !after.returns.is_empty()
        && before.returns != after.returns
        && !(after.returns.len() == 1 && after.constant_return)
    {
        warn(
            "output",
            "Return behavior changed. Recheck the type and value for previously valid inputs.",
        );
    }
    rows
}
