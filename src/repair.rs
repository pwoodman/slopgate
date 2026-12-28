//! Scoped syntax-tree repairs. Paths are caller supplied. Tracebacks only select
//! lines in those files and never authorize reads or count as test evidence.
use crate::{engine::Engine, grammar, util, Result, SgError};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Instant,
};
use tree_sitter::Node;

mod analysis;
pub(crate) mod call_graph;
pub(crate) mod evidence;
pub(crate) mod lines;
pub(crate) mod symbols;

fn error(message: &str) -> SgError {
    SgError::fail("repair", message)
}

fn read(engine: &Engine, path: &str) -> Result<String> {
    if language(path).is_none()
        || path.replace('\\', "/").split('/').any(|part| {
            matches!(
                part.trim_end_matches(['.', ' '])
                    .to_ascii_lowercase()
                    .as_str(),
                ".git" | ".slopgate"
            )
        })
    {
        return Err(error("Choose a supported project source file."));
    }
    let file = util::resolve_inside(&engine.root, path)?;
    if !file.is_file() {
        return Err(error("Choose an existing file."));
    }
    let data = util::read_bytes_limited(&file, engine.policy.max_file_bytes.min(512 * 1024))?;
    String::from_utf8(data).map_err(|_| error("Expected UTF-8 source."))
}

fn parse(text: &str) -> Result<tree_sitter::Tree> {
    let tree = grammar::parse_bounded("python", text, Instant::now()).ok_or_else(|| {
        SgError::unverified(
            "parse_budget",
            "Python parsing did not complete within the available budget.",
        )
    })?;
    if tree.root_node().has_error() {
        return Err(error(
            "Incomplete Python syntax. Inspect the file and correct the syntax first.",
        ));
    }
    // The Python grammar can recover an empty suite without an ERROR node.
    walk(tree.root_node(), |n| {
        if n.kind() == "block" {
            let mut children = n.walk();
            if n.named_children(&mut children)
                .all(|child| child.kind() == "comment")
            {
                return Err(error(
                    "Incomplete Python block. Supply a complete function.",
                ));
            }
        }
        Ok(())
    })?;
    Ok(tree)
}

fn walk<'tree>(root: Node<'tree>, mut visit: impl FnMut(Node<'tree>) -> Result<()>) -> Result<()> {
    let mut cursor = root.walk();
    loop {
        visit(cursor.node())?;
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Ok(());
            }
        }
    }
}

pub(crate) fn language(path: &str) -> Option<&'static str> {
    match path.rsplit('.').next()? {
        "py" => Some("python"),
        "js" | "mjs" | "cjs" | "jsx" => Some("javascript"),
        "ts" | "mts" | "cts" => Some("typescript"),
        "tsx" => Some("tsx"),
        "java" => Some("java"),
        "go" => Some("go"),
        "rs" => Some("rust"),
        _ => None,
    }
}
trait RepairLanguage {
    fn tree(&self, text: &str) -> Result<tree_sitter::Tree>;
    fn header<'a>(&self, src: &'a str, n: Node<'_>) -> Result<&'a str>;
}
impl RepairLanguage for str {
    fn tree(&self, text: &str) -> Result<tree_sitter::Tree> {
        if self == "python" {
            return parse(text);
        }
        grammar::parse_bounded(self, text, Instant::now())
            .filter(|t| !t.root_node().has_error())
            .ok_or_else(|| error("Expected complete syntax within parse budget."))
    }
    fn header<'a>(&self, src: &'a str, n: Node<'_>) -> Result<&'a str> {
        if self == "python" {
            return signature(src, n);
        }
        let body = n
            .child_by_field_name("body")
            .ok_or_else(|| error("No editable body."))?;
        Ok(src[n.start_byte()..body.start_byte()].trim_end())
    }
}
fn functions<'a>(root: Node<'a>, source: &str) -> Vec<(String, Node<'a>)> {
    fn name<'a>(n: Node<'_>, src: &'a str) -> Option<&'a str> {
        let id = n
            .child_by_field_name("name")
            .or_else(|| {
                n.child_by_field_name("type")
                    .filter(|_| n.kind() == "impl_item")
            })
            .or_else(|| {
                let p = n.parent()?;
                if !matches!(
                    n.kind(),
                    "arrow_function"
                        | "function_expression"
                        | "closure_expression"
                        | "func_literal"
                        | "lambda_expression"
                ) {
                    return None;
                }
                p.child_by_field_name("name")
                    .or_else(|| p.child_by_field_name("pattern"))
                    .or_else(|| p.child_by_field_name("left"))
                    .or_else(|| p.child_by_field_name("key"))
            })?;
        src.get(id.byte_range()).filter(|v| v.len() <= 256)
    }
    let func = |n: Node<'_>| {
        matches!(
            n.kind(),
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
    };
    let mut rows = vec![];
    let _ = walk(root, |n| {
        if func(n) {
            let Some(id) = name(n, source) else {
                return Ok(());
            };
            let mut names = vec![id];
            if let Some(receiver) = n.child_by_field_name("receiver") {
                if let Some(ty) = source[receiver.byte_range()]
                    .trim_matches(['(', ')'])
                    .split_whitespace()
                    .last()
                {
                    names.push(ty.trim_start_matches('*'));
                }
            }
            let mut parent = n.parent();
            for _ in 0..64 {
                let Some(p) = parent else { break };
                if func(p)
                    || matches!(
                        p.kind(),
                        "class_definition"
                            | "class_declaration"
                            | "impl_item"
                            | "trait_item"
                            | "mod_item"
                    )
                {
                    if let Some(owner) = name(p, source) {
                        names.push(owner);
                    }
                }
                parent = p.parent();
            }
            names.reverse();
            rows.push((names.join("."), n));
        }
        Ok(())
    });
    rows
}

fn signature<'a>(src: &'a str, n: Node<'_>) -> Result<&'a str> {
    // A leading comment in a suite may precede tree-sitter's block node.
    // Only the function's own colon terminates the declaration.
    let mut cursor = n.walk();
    let colon = n
        .children(&mut cursor)
        .find(|child| child.kind() == ":")
        .ok_or_else(|| error("Missing function header."))?;
    Ok(&src[n.start_byte()..colon.end_byte()])
}

/// Use the same owner traversal as symbol edits. Never guess an owner from
/// declaration order when names collide.
pub(crate) struct Declaration {
    pub name: String,
    pub start: u32,
    pub end: u32,
    pub first_statement: Option<u32>,
}

pub(crate) fn declarations(path: &str, src: &str) -> Result<Vec<Declaration>> {
    let Some(lang) = language(path) else {
        return Ok(Vec::new());
    };
    if src.len() > 512 * 1024 {
        return Ok(Vec::new());
    }
    let tree = lang.tree(src)?;
    Ok(functions(tree.root_node(), src)
        .into_iter()
        .map(|(name, node)| Declaration {
            name,
            start: node.start_position().row as u32 + 1,
            end: node.end_position().row as u32 + 1,
            first_statement: lines::first_statement(node),
        })
        .collect())
}

fn unique<'a>(root: Node<'a>, src: &str, name: &str) -> Result<Node<'a>> {
    let mut items = functions(root, src).into_iter().filter(|(s, _)| s == name);
    let Some((_, n)) = items.next() else {
        return Err(error("Use the exact function or Class.method name."));
    };
    if items.next().is_some() {
        return Err(error(
            "Ambiguous definition. Use a unique exact span instead.",
        ));
    }
    Ok(n)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SymbolEdit {
    pub path: String,
    pub symbol: String,
    pub replace: String,
    pub expected_hash: String,
}

#[derive(Default)]
pub(crate) struct Review {
    pub unresolved: BTreeSet<String>,
    pub risks: Vec<Value>,
    health: Vec<Value>,
    unchanged: Vec<String>,
}

impl Review {
    pub(crate) fn require_health(&self, minimum: u64) -> Result<()> {
        if self.health.is_empty() {
            return Err(error("No symbol health data. No changes applied."));
        }
        for row in &self.health {
            if row["after"].as_u64().is_none_or(|score| score < minimum) {
                return Err(SgError::fail(
                    "health_threshold",
                    format!(
                        "{} in {} scored {} of 10, below {minimum}. No changes applied. Review {}",
                        row["symbol"], row["path"], row["after"], row["deductions"]
                    ),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn attach(mut self, result: &mut Value, full: bool) {
        if !self.health.is_empty() {
            if !full {
                for row in &mut self.health {
                    if let Some(obj) = row.as_object_mut() {
                        obj.remove("deductions");
                        if obj["review"].as_array().is_some_and(Vec::is_empty) {
                            obj.remove("review");
                        }
                    }
                }
            }
            result["symbol_health"] = json!(self.health);
        }
        if !self.unchanged.is_empty() {
            result["unchanged_symbols"] = json!(self.unchanged);
        }
        if !self.unresolved.is_empty() {
            result["unresolved_local_calls"] =
                json!(self.unresolved.into_iter().take(3).collect::<Vec<_>>());
        }
        // An ordinary return expression edit is only useful to report when
        // a caller assertion can be identified. Prioritize specific risks in
        // a batch so one large definition cannot crowd out every other edit.
        self.risks
            .retain(|risk| risk["kind"] != "output" || risk["recheck"].is_object());
        self.risks.sort_by_key(|risk| {
            (
                matches!(risk["kind"].as_str(), Some("state" | "output")),
                risk["recheck"]["reported_pass"] != true,
                risk["recheck"].is_null(),
            )
        });
        if !self.risks.is_empty() {
            let limit = if full { 36 } else { 4 };
            let count = self.risks.len();
            result["regression_risks"] =
                json!(self.risks.into_iter().take(limit).collect::<Vec<_>>());
            if count > limit {
                result["omitted_risks"] = json!(count - limit);
            }
        }
    }
}

/// Compile coordinated symbol edits against one byte snapshot per file.
/// The normal patch transaction rechecks scope and hashes before committing.
pub(crate) fn replacements(
    engine: &Engine,
    requested: &[SymbolEdit],
) -> Result<(Vec<crate::patch::Edit>, Review)> {
    scoped_replacements(engine, requested, false)
}

pub(crate) fn scoped_replacements(
    engine: &Engine,
    requested: &[SymbolEdit],
    body_only: bool,
) -> Result<(Vec<crate::patch::Edit>, Review)> {
    let mut files: Vec<(String, Vec<&SymbolEdit>)> = vec![];
    for edit in requested {
        let path = edit.path.replace('\\', "/");
        if let Some((_, group)) = files.iter_mut().find(|(p, _)| *p == path) {
            group.push(edit);
        } else {
            files.push((path, vec![edit]));
        }
    }
    let mut edits = vec![];
    let mut review = Review::default();
    for (path, group) in files {
        let src = read(engine, &path)?;
        let hash = util::sha256_hex(src.as_bytes());
        if group
            .iter()
            .any(|edit| !util::hash_eq(&hash, &edit.expected_hash))
        {
            return Err(SgError::fail(
                "hash_conflict",
                "File changed. Inspect the functions again.",
            ));
        }
        let lang = language(&path).ok_or_else(|| error("Unsupported repair language"))?;
        let tree = lang.tree(&src)?;
        let root = tree.root_node();
        let defs = functions(root, &src);
        let declared = defs.iter().map(|(name, _)| name.as_str()).collect();
        let classes = class_names(root, &src);
        let mut spans = BTreeMap::new();
        let mut changed = false;
        for edit in group {
            let old = unique(root, &src, &edit.symbol)?;
            let expanded;
            let edit = if body_only {
                if lang != "python" {
                    return Err(error("body_only supports Python symbols only."));
                }
                expanded = body_edit(&src, old, edit)?;
                &expanded
            } else {
                edit
            };
            let replacement = match if lang == "python" {
                replacement(&src, old, edit, &classes, &declared, &mut review)?
            } else {
                let prior = &src[old.byte_range()];
                let mut text = edit.replace.trim().replace("\r\n", "\n");
                if util::newline_style(src.as_bytes()) == "crlf" {
                    text = text.replace('\n', "\r\n");
                }
                for key in [
                    "throw ",
                    "panic!",
                    "return err",
                    "return Err",
                    "return nil,",
                    "return null",
                    "return false",
                ] {
                    if prior.matches(key).count() != text.matches(key).count() {
                        review.risks.push(json!({"kind":"error_path","symbol":edit.symbol,"path":edit.path,"change":key.trim(),"advice":"Recheck error cases and callers."}));
                    }
                }
                (prior != text).then_some(text)
            } {
                Some(text) => {
                    changed = true;
                    text
                }
                None => {
                    // Keep the span for duplicate detection and final structural validation.
                    review.unchanged.push(format!("{path}:{}", edit.symbol));
                    src[old.byte_range()].to_owned()
                }
            };
            if spans
                .insert(
                    old.start_byte(),
                    (old.end_byte(), edit.symbol.clone(), replacement),
                )
                .is_some()
            {
                return Err(SgError::fail(
                    "invalid_response",
                    "Duplicate symbol. Specify each function only once.",
                ));
            }
        }
        // Every requested file must still have a real edit and pass all scope checks.
        if !changed {
            return Err(error("No change. Recheck the failing call."));
        }
        let mut next = String::new();
        let mut end = 0;
        let mut expected = vec![];
        for (start, (stop, symbol, replacement)) in &spans {
            if end > *start {
                return Err(error("Overlapping nested symbols"));
            }
            next.push_str(&src[end..*start]);
            let offset = next.len();
            next.push_str(replacement);
            expected.push((symbol, offset..next.len()));
            end = *stop;
        }
        next.push_str(&src[end..]);
        if lang == "python" {
            lines::check_python(&next)?;
        }
        let updated = lang.tree(&next)?;
        for (symbol, range) in expected {
            let new = unique(updated.root_node(), &next, symbol)?;
            let old = unique(root, &src, symbol)?;
            if new.byte_range() != range || lang.header(&src, old)? != lang.header(&next, new)? {
                return Err(error("Replacement exceeds the original function boundary."));
            }
            review
                .health
                .push(symbols::change(&path, symbol, old, &src, new, &next));
        }
        let start = *spans
            .first_key_value()
            .ok_or_else(|| error("Missing symbol span"))?
            .0;
        let suffix = src.len() - end;
        edits.push(crate::patch::Edit {
            path,
            search: src[start..end].into(),
            replace: next[start..next.len() - suffix].into(),
            expected_hash: hash,
        });
    }
    Ok((edits, review))
}

// Send body statements only. The complete replacement goes through the same
// signature, scope, indentation, syntax and atomic commit checks as a full def.
fn body_edit(src: &str, old: Node<'_>, edit: &SymbolEdit) -> Result<SymbolEdit> {
    let header = signature(src, old)?.replace("\r\n", "\n");
    let raw = edit.replace.replace("\r\n", "\n");
    // A model sometimes echoes the signature before the statements. Accept
    // only a byte-identical header and still build the edit from the original.
    let raw = raw.trim_start_matches('\n');
    let text = raw
        .strip_prefix(&header)
        .unwrap_or(raw)
        .trim_start_matches('\n')
        .trim_end();
    if text.is_empty() {
        return Err(error("Supply nonempty Python body statements."));
    }
    let prefix = &text[..text.len() - text.trim_start_matches([' ', '\t']).len()];
    let mut replacement = header;
    let suite = old
        .child_by_field_name("body")
        .ok_or_else(|| error("Missing function body"))?;
    let mut cursor = suite.walk();
    let first = suite
        .named_children(&mut cursor)
        .find(|n| n.kind() != "comment");
    if let Some(doc) = first.filter(|n| {
        n.kind() == "expression_statement" && n.named_child(0).is_some_and(|x| x.kind() == "string")
    }) {
        let literal = &src[doc.byte_range()];
        if literal.contains('\n') {
            return Err(error(
                "Use a full definition or exact span for a multiline docstring.",
            ));
        }
        replacement.push_str("\n    ");
        replacement.push_str(literal);
    }
    for line in text.lines() {
        replacement.push_str("\n    ");
        if !line.trim().is_empty() {
            replacement.push_str(
                line.strip_prefix(prefix)
                    .ok_or_else(|| error("Use consistent body indentation."))?,
            );
        }
    }
    let tree = parse(&replacement)?;
    let function = tree
        .root_node()
        .named_child(0)
        .ok_or_else(|| error("Missing definition"))?;
    // An existing local helper may need to stay in the replacement body.
    // Count signatures, including repeated definitions in different branches.
    let mut local = BTreeMap::<String, usize>::new();
    walk(suite, |n| {
        if matches!(n.kind(), "function_definition" | "class_definition") {
            *local
                .entry(signature(src, n)?.replace("\r\n", "\n"))
                .or_default() += 1;
        }
        Ok(())
    })?;
    walk(function, |n| {
        if n.id() != function.id() && matches!(n.kind(), "function_definition" | "class_definition")
        {
            let count = local
                .entry(signature(&replacement, n)?.to_owned())
                .or_default();
            if *count == 0 {
                return Err(error("Submit only body statements. New nested definitions are outside body_only scope."));
            }
            *count -= 1;
        }
        if n.kind() == "string" && n.start_position().row != n.end_position().row {
            return Err(error(
                "Use an exact span to preserve multiline literal indentation.",
            ));
        }
        Ok(())
    })?;
    Ok(SymbolEdit {
        path: edit.path.clone(),
        symbol: edit.symbol.clone(),
        expected_hash: edit.expected_hash.clone(),
        replace: replacement,
    })
}

fn replacement(
    src: &str,
    old: Node<'_>,
    edit: &SymbolEdit,
    classes: &BTreeSet<&str>,
    declared: &BTreeSet<&str>,
    review: &mut Review,
) -> Result<Option<String>> {
    let indent = &src[old.start_byte() - old.start_position().column..old.start_byte()];
    if !indent.trim().is_empty() {
        return Err(error("Cannot isolate the function indentation."));
    }
    // Accept a copied method at its existing indentation. Never infer an
    // indentation level or silently discard a changed decorator.
    let raw = edit.replace.trim_end().replace("\r\n", "\n");
    let mut body = if !indent.is_empty() && raw.starts_with(indent) {
        raw.lines()
            .map(|line| {
                if line.trim().is_empty() {
                    Ok("")
                } else {
                    line.strip_prefix(indent)
                        .ok_or_else(|| error("Inconsistent method indentation."))
                }
            })
            .collect::<Result<Vec<_>>>()?
            .join("\n")
    } else {
        raw
    };
    if body.starts_with('@') {
        let decorated = old
            .parent()
            .filter(|p| p.kind() == "decorated_definition")
            .ok_or_else(|| error("Cannot add a decorator in a scoped repair."))?;
        let prefix = src[decorated.start_byte()..old.start_byte()]
            .replace("\r\n", "\n")
            .replace(&format!("\n{indent}"), "\n");
        body = body
            .strip_prefix(&prefix)
            .ok_or_else(|| error("Omit decorators or copy them exactly."))?
            .to_owned();
    }
    let candidate = parse(&body)?;
    let root = candidate.root_node();
    let Some(new) = root.named_child(0) else {
        return Err(error("Supply one complete definition."));
    };
    if root.named_child_count() != 1
        || new.kind() != "function_definition"
        || new.start_byte() != 0
        || new.end_byte() != body.len()
        || signature(&body, new)? != signature(src, old)?.replace("\r\n", "\n")
    {
        return Err(error("Supply exactly one unindented def with the original signature. Existing decorators stay in place."));
    }
    // Reindenting a multiline literal would silently change its value.
    if !indent.is_empty() && body.contains('\n') {
        walk(new, |n| {
            if n.kind() == "string" && n.start_position().row != n.end_position().row {
                return Err(error(
                    "Use an exact search span for methods with multiline strings.",
                ));
            }
            Ok(())
        })?;
    }
    // The checked header already contains exact source indentation on
    // continuation lines. Only the new suite needs the method indentation.
    let (header, suite) = body.split_at(signature(&body, new)?.len());
    let replacement = format!("{header}{}", suite.replace('\n', &format!("\n{indent}")));
    if src[old.byte_range()].replace("\r\n", "\n") == replacement {
        return Ok(None);
    }
    // A local class may also inherit or dynamically receive methods. Report
    // only newly added calls, and never use this heuristic to block a patch.
    let owner = edit.symbol.rsplit_once('.').map(|(class, _)| class);
    let prior = calls(old, src, classes, owner)?;
    let current = calls(new, &body, classes, owner)?;
    review.unresolved.extend(
        current
            .difference(&prior)
            .filter(|name| name.contains('.') && !declared.contains(name.as_str()))
            .take(3)
            .map(|name| crate::engine::clip(&util::redact(name), 120).to_owned()),
    );
    review
        .risks
        .extend(analysis::risks(old, src, new, &body, edit));
    Ok(Some(if util::newline_style(src.as_bytes()) == "crlf" {
        replacement.replace('\n', "\r\n")
    } else {
        replacement
    }))
}

fn frame(line: &str) -> Option<(&str, usize)> {
    let (file, rest) = line
        .trim()
        .strip_prefix("File \"")?
        .split_once("\", line ")?;
    Some((
        file.rsplit(['\\', '/']).next()?,
        rest.split(',').next()?.parse().ok()?,
    ))
}

fn class_names<'a>(root: Node<'_>, src: &'a str) -> BTreeSet<&'a str> {
    let mut c = root.walk();
    root.named_children(&mut c)
        .map(|n| n.child_by_field_name("definition").unwrap_or(n))
        .filter(|n| n.kind() == "class_definition")
        .filter_map(|n| n.child_by_field_name("name"))
        .map(|id| &src[id.byte_range()])
        .collect()
}

fn calls(
    node: Node<'_>,
    src: &str,
    classes: &BTreeSet<&str>,
    scope: Option<&str>,
) -> Result<BTreeSet<String>> {
    calls_before(node, src, classes, scope, usize::MAX)
}

fn calls_before(
    node: Node<'_>,
    src: &str,
    classes: &BTreeSet<&str>,
    scope: Option<&str>,
    end: usize,
) -> Result<BTreeSet<String>> {
    bound_calls(node, src, classes, scope, end, &BTreeMap::new())
}

type Receivers<'a> = BTreeMap<&'a str, BTreeMap<&'a str, Option<&'a str>>>;

// Only trust a direct constructor assignment when all observed assignments
// agree. Unknown or conflicting assignments retain the untyped alternatives.
fn receivers<'a>(
    defs: &'a [(String, Node<'_>)],
    src: &'a str,
    classes: &BTreeSet<&'a str>,
) -> Result<Receivers<'a>> {
    let mut bindings = Receivers::new();
    for (name, method) in defs {
        let Some((class, _)) = name.split_once('.') else {
            continue;
        };
        walk(*method, |n| {
            if !matches!(n.kind(), "assignment" | "augmented_assignment") {
                return Ok(());
            }
            let Some(left) = n.child_by_field_name("left") else {
                return Ok(());
            };
            if left.kind() != "attribute"
                || !left
                    .child_by_field_name("object")
                    .is_some_and(|o| &src[o.byte_range()] == "self")
            {
                return Ok(());
            }
            let owner = n
                .child_by_field_name("right")
                .filter(|r| r.kind() == "call")
                .and_then(|r| r.child_by_field_name("function"))
                .and_then(|f| classes.get(&src[f.byte_range()]).copied());
            bindings
                .entry(class)
                .or_default()
                .entry(&src[left.byte_range()])
                .and_modify(|old| {
                    if *old != owner {
                        *old = None
                    }
                })
                .or_insert(owner);
            Ok(())
        })?;
    }
    Ok(bindings)
}

fn bound_calls(
    node: Node<'_>,
    src: &str,
    classes: &BTreeSet<&str>,
    scope: Option<&str>,
    end: usize,
    bindings: &Receivers<'_>,
) -> Result<BTreeSet<String>> {
    let locals = local_receivers(node, src, classes, end)?;
    resolved_calls(node, src, classes, scope, end, bindings, &locals)
}

// A local constructor assignment is evidence for this function only. Competing
// assignments invalidate the guess instead of selecting the last branch visited.
fn local_receivers(
    node: Node<'_>,
    src: &str,
    classes: &BTreeSet<&str>,
    end: usize,
) -> Result<BTreeMap<String, Option<String>>> {
    let mut locals = BTreeMap::new();
    walk(node, |n| {
        if n.end_byte() > end
            || !matches!(
                n.kind(),
                "assignment" | "augmented_assignment" | "for_statement" | "named_expression"
            )
        {
            return Ok(());
        }
        let Some(id) = n
            .child_by_field_name("left")
            .or_else(|| n.child_by_field_name("name"))
            .filter(|id| id.kind() == "identifier")
        else {
            return Ok(());
        };
        let owner = n
            .child_by_field_name("right")
            .filter(|v| n.kind() == "assignment" && v.kind() == "call")
            .and_then(|v| v.child_by_field_name("function"))
            .and_then(|f| classes.get(&src[f.byte_range()]))
            .map(|s| s.to_string());
        locals
            .entry(src[id.byte_range()].to_owned())
            .and_modify(|old| {
                if *old != owner {
                    *old = None;
                }
            })
            .or_insert(owner);
        Ok(())
    })?;
    Ok(locals)
}

fn resolved_calls(
    node: Node<'_>,
    src: &str,
    classes: &BTreeSet<&str>,
    scope: Option<&str>,
    end: usize,
    bindings: &Receivers<'_>,
    locals: &BTreeMap<String, Option<String>>,
) -> Result<BTreeSet<String>> {
    let receiver = |obj: Node<'_>| {
        let key = &src[obj.byte_range()];
        if matches!(key, "self" | "cls") {
            return scope;
        }
        if let Some(class) = locals.get(key) {
            return class.as_deref();
        }
        if obj.kind() == "call" {
            return obj
                .child_by_field_name("function")
                .and_then(|f| classes.get(&src[f.byte_range()]))
                .copied();
        }
        classes
            .get(key)
            .copied()
            .or_else(|| bindings.get(scope?)?.get(key).copied().flatten())
    };
    let mut out = BTreeSet::new();
    walk(node, |n| {
        if n.kind() == "subscript" && n.start_byte() < end {
            if let Some(owner) = n.child_by_field_name("value").and_then(receiver) {
                let method = match n.parent() {
                    Some(p)
                        if p.kind() == "assignment" && p.child_by_field_name("left") == Some(n) =>
                    {
                        "__setitem__"
                    }
                    Some(p) if p.kind() == "delete_statement" => "__delitem__",
                    _ => "__getitem__",
                };
                out.insert(format!("{owner}.{method}"));
            }
        }
        if n.kind() == "call" && n.start_byte() < end {
            if let Some(f) = n.child_by_field_name("function") {
                let name = f.child_by_field_name("attribute").unwrap_or(f);
                if name.kind() == "identifier" {
                    let called = &src[name.byte_range()];
                    // Restrict an explicit class receiver to that class. For
                    // instance calls without a known type, retain alternatives.
                    let owner = f.child_by_field_name("object").and_then(receiver);
                    if let Some(class) = owner {
                        out.insert(format!("{class}.{called}"));
                    } else {
                        out.insert(called.to_owned());
                    }
                    if f.kind() == "identifier" {
                        let protocol = match called {
                            "list" | "tuple" | "iter" | "set" | "sorted" | "enumerate" => {
                                Some("__iter__")
                            }
                            "len" => Some("__len__"),
                            "next" => Some("__next__"),
                            "reversed" => Some("__reversed__"),
                            "str" => Some("__str__"),
                            _ => None,
                        };
                        if let Some(method) = protocol {
                            if let Some(owner) = n
                                .child_by_field_name("arguments")
                                .and_then(|a| a.named_child(0))
                                .and_then(receiver)
                            {
                                out.insert(format!("{owner}.{method}"));
                            } else if classes.len() == 1 {
                                out.insert(method.to_owned());
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    })?;
    Ok(out)
}

fn matches_call(calls: &BTreeSet<String>, symbol: &str) -> bool {
    calls.contains(symbol)
        || calls.contains(symbol.rsplit('.').next().unwrap_or(symbol))
        || symbol
            .strip_suffix(".__init__")
            .is_some_and(|class| calls.contains(class))
}

#[derive(Default)]
struct Candidate {
    callers: BTreeSet<usize>,
    frame: bool,
    direct: bool,
    helper: bool,
    writer: bool,
    proposed: bool,
}

impl Candidate {
    fn priority(&self, name: &str) -> (u8, &'static str) {
        if self.frame {
            (0, "implementation traceback")
        } else if self.direct {
            (1, "called at failing check")
        } else if self.writer {
            (2, "writes state read by failing call")
        } else if self.helper {
            (3, "local callee of suspect")
        } else if self.proposed {
            (4, "proposed edit")
        } else if name.ends_with(".__init__") {
            (6, "constructor in test setup")
        } else {
            (5, "called in failing test")
        }
    }
}

fn covers(node: Node<'_>, line: usize) -> bool {
    node.start_position().row < line && node.end_position().row >= line - 1
}

// Expected string literals can contain text that looks like an assertion.
fn assertion_concern(span: Node<'_>, src: &str, after_exception: bool) -> Result<&'static str> {
    let (mut payload, mut exception, mut boundary, mut stringify) = (false, false, false, false);
    walk(span, |n| {
        if let Some(attr) = n.child_by_field_name("attribute") {
            match &src[attr.byte_range()] {
                "args" if after_exception => payload = true,
                "exception" | "value" if after_exception => exception = true,
                "assertGreater" | "assertGreaterEqual" | "assertLess" | "assertLessEqual" => {
                    boundary = true;
                }
                _ => {}
            }
        }
        if n.kind() == "call" {
            stringify |= n
                .child_by_field_name("function")
                .is_some_and(|f| &src[f.byte_range()] == "str");
        }
        boundary |= matches!(n.kind(), "<" | ">" | "<=" | ">=");
        Ok(())
    })?;
    Ok(if payload || exception && stringify {
        "exception_payload"
    } else if exception {
        "exception_type"
    } else if after_exception {
        "post_failure"
    } else if boundary {
        "boundary"
    } else {
        "output"
    })
}

// Prefer the failing statement to unrelated calls in setup. Exception argument
// assertions refer back to the call inside the preceding with block.
fn focal_calls(
    case: Node<'_>,
    line: usize,
    src: &str,
    classes: &BTreeSet<&str>,
) -> Result<BTreeSet<String>> {
    let mut statement = None;
    let mut previous = None;
    let mut bindings = BTreeMap::new();
    walk(case, |n| {
        if n.kind() == "with_statement" && n.end_position().row + 1 < line {
            previous = Some(n);
        }
        if n.kind() == "assignment" && n.end_position().row + 1 < line {
            if let (Some(left), Some(right)) = (
                n.child_by_field_name("left"),
                n.child_by_field_name("right"),
            ) {
                if left.kind() == "identifier" {
                    bindings.insert(&src[left.byte_range()], right);
                }
            }
        }
        if covers(n, line)
            && matches!(
                n.kind(),
                "with_statement" | "assert_statement" | "expression_statement"
            )
        {
            statement = Some(n);
        }
        Ok(())
    })?;
    let Some(node) = statement else {
        return Ok(BTreeSet::new());
    };
    let locals = local_receivers(case, src, classes, node.end_byte())?;
    let mut names = resolved_calls(
        node,
        src,
        classes,
        None,
        usize::MAX,
        &BTreeMap::new(),
        &locals,
    )?;
    // Follow one binding for "actual = calculate(...); assert actual == ...".
    // A receiver such as board.labels() should not promote Board() from setup.
    if !bindings.is_empty() {
        walk(node, |part| {
            if part.kind() == "identifier"
                && part
                    .parent()
                    .is_some_and(|p| !matches!(p.kind(), "attribute" | "call" | "assignment"))
            {
                if let Some(value) = bindings.remove(&src[part.byte_range()]) {
                    names.extend(resolved_calls(
                        value,
                        src,
                        classes,
                        None,
                        usize::MAX,
                        &BTreeMap::new(),
                        &locals,
                    )?);
                }
            }
            Ok(())
        })?;
    }
    if let Some(prior) = previous {
        if assertion_concern(node, src, true)?.starts_with("exception") {
            names.extend(calls(prior, src, classes, None)?);
        }
    }
    Ok(names)
}

fn evidence_line(src: &str, n: Node<'_>, kind: &str) -> Value {
    json!({"kind":kind, "line": n.start_position().row + 1,
           "source": crate::engine::clip(src[n.byte_range()].trim(), 140)})
}

fn flow(n: Node<'_>, src: &str) -> Result<Vec<Value>> {
    let mut rows = vec![];
    walk(n, |node| {
        let (kind, span) = match node.kind() {
            "assignment" | "augmented_assignment" | "delete_statement" => ("write", node),
            "return_statement" | "yield" => ("output", node),
            "raise_statement" => ("raise", node),
            "if_statement" | "elif_clause" | "while_statement" => (
                "condition",
                node.child_by_field_name("condition").unwrap_or(node),
            ),
            "call"
                if node
                    .parent()
                    .is_some_and(|p| p.kind() == "expression_statement") =>
            {
                ("call", node)
            }
            _ => return Ok(()),
        };
        if rows.len() < 8 {
            rows.push(evidence_line(src, span, kind));
        }
        Ok(())
    })?;
    Ok(rows)
}

fn contracts(
    cases: &[(String, Node<'_>)],
    src: &str,
    classes: &BTreeSet<&str>,
    related: &BTreeSet<String>,
    marked: &BTreeMap<usize, BTreeSet<usize>>,
    passed: &BTreeSet<String>,
    writers: &BTreeMap<String, BTreeSet<String>>,
) -> Result<Vec<Value>> {
    let mut rows = vec![];
    for (name, node) in cases {
        let lines = marked.get(&node.start_byte());
        let failed = lines.is_some();
        let reported_pass = !failed && passed.contains(name);
        let links = calls(*node, src, classes, None)?;
        let relevant: Vec<_> = related.iter().filter(|s| matches_call(&links, s)).collect();
        if !failed && relevant.is_empty() {
            continue;
        }
        let mut exception = None;
        walk(*node, |n| {
            let label = if n.kind() == "assert_statement" {
                "assertion"
            } else if let Some(attr) = n
                .child_by_field_name("function")
                .and_then(|f| f.child_by_field_name("attribute"))
            {
                match &src[attr.byte_range()] {
                    "assertRaises" | "assertRaisesRegex" => "exception",
                    "raises"
                        if n.child_by_field_name("function")
                            .and_then(|f| f.child_by_field_name("object"))
                            .is_some_and(|object| &src[object.byte_range()] == "pytest") =>
                    {
                        "exception"
                    }
                    "assertEqual"
                    | "assertNotEqual"
                    | "assertListEqual"
                    | "assertTupleEqual"
                    | "assertSetEqual"
                    | "assertCountEqual"
                    | "assertSequenceEqual"
                    | "assertAlmostEqual"
                    | "assertDictEqual"
                    | "assertIs"
                    | "assertIsNot"
                    | "assertIsInstance"
                    | "assertIsNotNone"
                    | "assertIsNone"
                    | "assertTrue"
                    | "assertFalse"
                    | "assertIn"
                    | "assertNotIn"
                    | "assertGreater"
                    | "assertGreaterEqual"
                    | "assertLess"
                    | "assertLessEqual" => "assertion",
                    _ => return Ok(()),
                }
            } else {
                return Ok(());
            };
            // A with-statement carries the call under test in its suite.
            let mut span = n;
            if label == "exception" {
                while let Some(parent) = span.parent() {
                    if parent == *node || parent.kind() == "block" {
                        break;
                    }
                    span = parent;
                    if span.kind() == "with_statement" {
                        break;
                    }
                }
            }
            let at_failure = lines.is_some_and(|set| set.iter().any(|&line| covers(span, line)));
            let concern = if label == "exception" {
                exception = Some(span);
                "exception"
            } else {
                assertion_concern(
                    span,
                    src,
                    exception.is_some_and(|prior| prior.end_byte() < span.start_byte()),
                )?
            };
            // Reserve space for nearby behavior even when one failing test
            // contains many assertions. Keep the intermediate set bounded.
            let key = (!at_failure, !reported_pass, !failed, concern == "output");
            if rows.iter().filter(|(k, _)| *k == key).count() >= 4 {
                return Ok(());
            }
            let mut subject = calls(span, src, classes, None)?;
            if let Some(prior) = exception.filter(|prior| prior.end_byte() < span.start_byte()) {
                subject.extend(calls(prior, src, classes, None)?);
            }
            let mut symbols: Vec<_> = relevant
                .iter()
                .copied()
                .filter(|s| matches_call(&subject, s))
                .collect();
            if symbols.is_empty() || symbols.iter().any(|name| writers.contains_key(*name)) {
                let earlier = calls_before(*node, src, classes, None, span.start_byte())?;
                let indirect = symbols.is_empty();
                for writer in relevant.iter().copied() {
                    if !symbols.contains(&writer)
                        && matches_call(&earlier, writer)
                        && (indirect
                            || symbols
                                .iter()
                                .any(|s| writers.get(*s).is_some_and(|w| w.contains(writer))))
                    {
                        symbols.push(writer);
                    }
                }
            }
            if symbols.is_empty() && !failed {
                return Ok(());
            }
            let mut row = evidence_line(src, span, label);
            row["case"] = json!(name);
            row["in_traceback"] = json!(failed);
            row["concern"] = json!(concern);
            row["symbols"] = json!(symbols.into_iter().take(3).collect::<Vec<_>>());
            if at_failure {
                row["at_failure"] = json!(true);
            }
            if reported_pass {
                row["reported_pass"] = json!(true);
            }
            rows.push((key, row));
            Ok(())
        })?;
    }
    rows.sort_by_key(|(key, _)| *key);
    Ok(rows.into_iter().take(12).map(|(_, row)| row).collect())
}

fn basename(p: &str) -> Option<&str> {
    Path::new(p).file_name()?.to_str()
}

/// Only read named scope members. A traceback can rank them, never add paths.
pub(crate) fn hint(
    engine: &Engine,
    scope: &[String],
    sample: &str,
    expanded: bool,
) -> Option<String> {
    if scope.len() > 12 || !sample.contains("File \"") {
        return None;
    }
    let (tests, mut files): (Vec<_>, Vec<_>) = scope
        .iter()
        .filter(|p| p.ends_with(".py"))
        .partition(|p| crate::engine::is_test_path(p));
    let frames: Vec<_> = sample
        .lines()
        .filter_map(frame)
        .map(|(path, _)| path)
        .take(64)
        .collect();
    let caller = tests
        .into_iter()
        .find(|p| basename(p).is_some_and(|f| frames.contains(&f)))?;
    files.sort_by_key(|p| std::cmp::Reverse(frames.iter().rposition(|f| Some(*f) == basename(p))));
    let (target, report) = files.iter().take(3).find_map(|p| {
        let r = focus_inner(engine, p, caller, sample, expanded, None, &[]).ok()?;
        r["candidates"][0]["symbol"].is_string().then_some((*p, r))
    })?;
    let case = report["cases"][0]["case"].as_str()?;
    let symbols = report["candidates"]
        .as_array()?
        .iter()
        .take(3)
        .filter_map(|r| r["symbol"].as_str())
        .map(|name| crate::engine::clip(name, 60))
        .collect::<Vec<_>>();
    if symbols.is_empty() {
        return None;
    }
    let mut hint = format!(
        "{} may involve {} in {}.",
        crate::engine::clip(case, 80),
        symbols.join(", "),
        crate::engine::clip(target, 100)
    );
    if expanded {
        if let Some(check) = report["contracts"]
            .as_array()?
            .iter()
            .find(|c| c["in_traceback"] == false)
        {
            hint.push_str(&format!(
                " Preserve {} at line {}.",
                check["case"].as_str()?,
                check["line"]
            ));
        }
        let also: Vec<_> = files
            .into_iter()
            .filter(|p| *p != target)
            .take(3)
            .cloned()
            .collect();
        if !also.is_empty() {
            if let Ok((links, _)) = coordinated(engine, target, caller, &also) {
                if let Some(link) = links.first() {
                    hint.push_str(&format!(" Check {link}"));
                }
            }
        }
    }
    Some(crate::engine::clip(&hint, 480).to_owned())
}

fn coordinated(
    engine: &Engine,
    target: &str,
    caller: &str,
    also: &[String],
) -> Result<(Vec<String>, Vec<Value>)> {
    let mut paths = BTreeSet::new();
    let mut versions = vec![];
    let mut pages = vec![];
    for path in std::iter::once(target)
        .chain(also.iter().map(String::as_str))
        .chain(std::iter::once(caller))
    {
        if !paths.insert(path.replace('\\', "/")) {
            return Err(error("Use distinct Python paths."));
        }
        let source = read(engine, path)?;
        if util::redact(&source) != source {
            return Err(error("Use inspect on redacted files instead."));
        }
        if path != target && path != caller {
            versions.push(json!({"path":path,"expected_hash":util::sha256_hex(source.as_bytes())}));
        }
        pages.push(json!({"path":path,"text":source,"from":1}));
    }
    Ok((
        crate::contracts::usage::links(&pages[0], &pages[1..]),
        versions,
    ))
}

pub(crate) struct Focus<'a> {
    pub target: &'a str,
    pub caller: &'a str,
    pub sample: &'a str,
    pub proposal: Option<(&'a str, &'a str)>,
    pub also: &'a [String],
    pub detail: &'a str,
    pub editable: &'a [String],
}

pub(crate) fn focus(engine: &Engine, request: Focus<'_>) -> Result<Value> {
    let Focus {
        target,
        caller,
        sample,
        proposal,
        also,
        detail,
        editable,
    } = request;
    if proposal.is_some_and(|(name, _)| !editable.is_empty() && !editable.iter().any(|x| x == name))
    {
        return Err(error(
            "Preview symbol is outside the supplied editable list.",
        ));
    }
    if language(target) != Some("python") {
        let lang = language(target).ok_or_else(|| error("Unsupported repair language"))?;
        let src = read(engine, target)?;
        let tree = lang.tree(&src)?;
        if util::redact(&src) != src {
            return Err(error("Use inspect on redacted files"));
        }
        let name = basename(target).ok_or_else(|| error("Invalid filename"))?;
        let frames = regex::Regex::new(&format!(r"{}:(\d+)", regex::escape(name)))
            .map_err(|_| error("Invalid stack frame"))?;
        let lines: Vec<_> = frames
            .captures_iter(sample)
            .take(32)
            .filter_map(|c| c.get(1)?.as_str().parse::<usize>().ok())
            .collect();
        let tests = if caller.is_empty() {
            String::new()
        } else {
            read(engine, caller)?
        };
        let observed = if tests.is_empty() {
            BTreeSet::new()
        } else {
            let caller_lang =
                language(caller).ok_or_else(|| error("Unsupported caller language."))?;
            let caller_tree = caller_lang.tree(&tests)?;
            symbols::call_names(caller_tree.root_node(), &tests)?
        };
        let mentioned = |sym: &str| observed.contains(sym.rsplit('.').next().unwrap_or(sym));
        let mut defs = functions(tree.root_node(), &src);
        if !editable.is_empty() {
            for name in editable {
                if defs.iter().filter(|(key, _)| key == name).count() != 1 {
                    return Err(error(
                        "Each editable name must match one unique definition.",
                    ));
                }
            }
            defs.retain(|(name, _)| editable.contains(name));
        }
        defs.sort_by_key(|(sym, n)| {
            (
                !lines.iter().any(|l| covers(*n, *l)),
                !mentioned(sym),
                n.byte_range().len(),
            )
        });
        let candidates=defs.into_iter().take(12).map(|(sym,n)|json!({"symbol":sym,"line":n.start_position().row+1,"signature":lang.header(&src,n).ok().map(|s|crate::engine::clip(s,200)),"stack_match":lines.iter().any(|l|covers(n,*l)),"caller_name_match":mentioned(&sym)})).collect::<Vec<_>>();
        let hash = util::sha256_hex(src.as_bytes());
        let mut out = json!({"path":target,"language":lang,"expected_hash":hash,"candidates":candidates,"frames":lines});
        if let Some((symbol, text)) = proposal {
            let (_, review) = replacements(
                engine,
                &[SymbolEdit {
                    path: target.into(),
                    symbol: symbol.into(),
                    replace: text.into(),
                    expected_hash: hash,
                }],
            )?;
            review.attach(&mut out, detail == "expanded");
            out["preview"] = json!(true);
        }
        return Ok(out);
    }
    let full = detail == "expanded";
    let minimal = detail == "minimal";
    let mut report = focus_inner(engine, target, caller, sample, true, proposal, editable)?;
    if !full {
        evidence::compact(&mut report);
        if minimal {
            evidence::minimal(&mut report);
        }
    }
    if !also.is_empty() {
        let (mut links, versions) = coordinated(engine, target, caller, also)?;
        if minimal && !full {
            links.truncate(1);
        }
        report["call_sites"] = json!(links);
        report["related_versions"] = json!(versions);
        report["next"]=json!("Check linked callers. Use patch_exact with also and evaluate=true for related implementation edits.");
    }
    Ok(report)
}

fn focus_inner(
    engine: &Engine,
    target: &str,
    caller: &str,
    sample: &str,
    details: bool,
    proposal: Option<(&str, &str)>,
    editable: &[String],
) -> Result<Value> {
    if (sample.is_empty() && proposal.is_none()) || sample.len() > 16384 {
        return Err(error("Supply up to 16 KiB of public failure output."));
    }
    if basename(target) == basename(caller) {
        return Err(error("Use distinct source and public caller file names."));
    }
    let src = read(engine, target)?;
    let tests = read(engine, caller)?;
    if util::redact(&tests) != tests || util::redact(&src) != src {
        return Err(error("Use inspect on redacted files instead."));
    }
    let tree = parse(&src)?;
    let other = parse(&tests)?;
    let defs = functions(tree.root_node(), &src);
    let classes = class_names(tree.root_node(), &src);
    let bindings = receivers(&defs, &src, &classes)?;
    let cases = functions(other.root_node(), &tests);
    let mut targets = BTreeMap::<String, Candidate>::new();
    let mut marked = BTreeMap::<usize, BTreeSet<usize>>::new();
    let mut definitions = BTreeMap::new();
    for (name, node) in &defs {
        definitions
            .entry(name.as_str())
            .and_modify(|entry| *entry = None)
            .or_insert(Some(*node));
    }
    let hash = util::sha256_hex(src.as_bytes());
    let mut review = Review::default();
    if let Some((symbol, body)) = proposal {
        let edit = SymbolEdit {
            path: target.into(),
            symbol: symbol.into(),
            replace: body.into(),
            expected_hash: hash.clone(),
        };
        // Use the same one-definition guard as patch_exact, without committing.
        let (staged, checked) = replacements(engine, &[edit])?;
        if staged[0].expected_hash != hash {
            return Err(error("Source changed during preview."));
        }
        review = checked;
        targets.entry(symbol.into()).or_default().proposed = true;
    }
    let mut context = Vec::new();
    let lines = sample.lines().collect::<Vec<_>>();
    for (index, (file, line)) in lines
        .iter()
        .enumerate()
        .filter_map(|(i, text)| frame(text).map(|f| (i, f)))
        .take(64)
    {
        let implementation = Some(file) == basename(target);
        if !implementation && Some(file) != basename(caller) {
            continue;
        }
        let all = if implementation { &defs } else { &cases };
        let Some((name, n)) = all.iter().find(|(_, n)| covers(*n, line)) else {
            continue;
        };
        if implementation {
            targets.entry(name.clone()).or_default().frame = true;
            continue;
        }
        if !marked.entry(n.start_byte()).or_default().insert(line) {
            continue;
        }
        let end = tests[n.byte_range()]
            .split_inclusive('\n')
            .take(line - n.start_position().row)
            .map(str::len)
            .sum::<usize>()
            + n.start_byte();
        let methods = calls_before(*n, &tests, &classes, None, end)?;
        let focal = focal_calls(*n, line, &tests, &classes)?;
        for (candidate, _) in &defs {
            if matches_call(&methods, candidate) || matches_call(&focal, candidate) {
                let t = targets.entry(candidate.clone()).or_default();
                t.callers.insert(n.start_byte());
                t.direct |= matches_call(&focal, candidate);
            }
        }
        if context.len() < 3 {
            // Keep the failing line in view even in a long test method.
            let offset = (line - n.start_position().row).saturating_sub(4);
            let excerpt = tests[n.byte_range()]
                .lines()
                .skip(offset)
                .take(8)
                .collect::<Vec<_>>()
                .join("\n");
            let safe = util::redact(&excerpt);
            let mut row =
                json!({"case":name,"line":line,"public_example":crate::engine::clip(&safe,440)});
            if let Some(message) = lines[index + 1..]
                .iter()
                .take_while(|l| {
                    !l.starts_with("===") && !l.starts_with("---") && !l.starts_with("Traceback")
                })
                .find(|l| {
                    l.split_once(':').is_some_and(|(kind, _)| {
                        kind.ends_with("Error") || kind.ends_with("Exception")
                    })
                })
            {
                row["reported"] = json!(crate::engine::clip(&util::redact(message), 180));
            }
            context.push(row);
        }
    }
    let names = targets.keys().take(16).cloned().collect();
    let writers = analysis::writers(&names, &definitions, &src);
    for (reader, sources) in &writers {
        if targets[reader].direct {
            for source in sources {
                if !targets[reader]
                    .callers
                    .is_disjoint(&targets[source].callers)
                {
                    if let Some(t) = targets.get_mut(source) {
                        t.writer = true;
                    }
                }
            }
        }
    }
    let roots: Vec<_> = targets
        .iter()
        .filter(|(_, t)| t.frame || t.direct || t.proposed || t.writer)
        .take(8)
        .map(|(name, _)| name.clone())
        .collect();
    for root in roots {
        let Some(node) = definitions[root.as_str()] else {
            continue;
        };
        let local = bound_calls(
            node,
            &src,
            &classes,
            root.rsplit_once('.').map(|p| p.0),
            usize::MAX,
            &bindings,
        )?;
        for (callee, _) in &defs {
            if *callee != root && matches_call(&local, callee) {
                targets.entry(callee.clone()).or_default().helper = true;
            }
        }
    }
    let mut ranked: Vec<_> = targets.into_iter().collect();
    if !editable.is_empty() {
        for name in editable {
            if !matches!(definitions.get(name.as_str()), Some(Some(_))) {
                return Err(error(
                    "Each editable name must match one unique definition.",
                ));
            }
        }
        ranked.retain(|(name, _)| editable.contains(name));
    }
    ranked.sort_by_key(|(name, t)| {
        (
            t.priority(name).0,
            std::cmp::Reverse(t.callers.len()),
            !t.helper,
        )
    });
    let mut suggestions = vec![];
    let mut related = BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    let mut affected = BTreeSet::new();
    if let Some((symbol, _)) = proposal {
        affected.insert(symbol.to_owned());
        // Tests often exercise a private helper through a public entry point.
        // Resolve one reverse edge within this file, never through imports.
        for (name, node) in &defs {
            if affected.len() >= 5 {
                break;
            }
            let owner = name.rsplit_once('.').map(|p| p.0);
            if name != symbol
                && matches_call(
                    &bound_calls(*node, &src, &classes, owner, usize::MAX, &bindings)?,
                    symbol,
                )
            {
                affected.insert(name.clone());
            }
        }
    }
    for (name, candidate) in ranked {
        let Some(Some(n)) = definitions.get(name.as_str()).copied() else {
            continue;
        };
        suggestions.push(json!({"symbol":name,"line":n.start_position().row+1,
            "signature":crate::engine::clip(&util::redact(signature(&src,n)?),160),
            "in_traceback":candidate.frame,"caller_count":candidate.callers.len(),
            "reason":candidate.priority(&name).1}));
        related.insert(name.clone());
        queue.push_back(name);
        if suggestions.len() == 5 {
            break;
        }
    }
    let mut report = json!({"target":target,"expected_hash":hash,
        "caller":caller,"caller_hash":util::sha256_hex(tests.as_bytes()),
        "diagnosis":crate::diagnosis::external(sample),"cases":context,
        "candidates":suggestions,"gate_evidence":false});
    if !editable.is_empty() {
        report["editable"] = json!(editable);
        if suggestions.is_empty() {
            report["scope_note"]=json!("No editable definition matched the observed call path. Inspect callers before editing.");
        }
    }
    if !details {
        return Ok(report);
    }
    // Only expand references from already relevant definitions. Resolution is
    // conservative for untyped receivers and exact for explicit local classes.
    let mut dependencies = vec![];
    let mut interfaces = Vec::new();
    while let Some(name) = queue.pop_front() {
        let node = definitions[name.as_str()].expect("only unique definitions are queued");
        let names = bound_calls(
            node,
            &src,
            &classes,
            name.rsplit_once('.').map(|(class, _)| class),
            usize::MAX,
            &bindings,
        )?;
        let mut links = vec![];
        for (callee, n) in &defs {
            if *callee == name
                || !matches_call(&names, callee)
                || definitions[callee.as_str()].is_none()
            {
                continue;
            }
            links.push(json!({"symbol":callee,"line":n.start_position().row+1}));
            if interfaces.len() < 4
                && callee.split_once('.').is_some_and(|(owner, _)| {
                    name.split_once('.').map(|p| p.0) != Some(owner)
                        && (names.contains(callee)
                            || (callee.ends_with(".__init__") && names.contains(owner)))
                })
            {
                interfaces.push(json!({"from":crate::engine::clip(&name,80),"to":crate::engine::clip(callee,80),
                    "signature":crate::engine::clip(signature(&src,*n)?,120),"line":n.start_position().row+1}));
            }
            if related.len() < 8 && related.insert(callee.clone()) {
                queue.push_back(callee.clone());
            }
            if links.len() == 4 {
                break;
            }
        }
        dependencies.push(json!({"symbol":name,"calls":links,"flow":flow(node,&src)?}));
    }
    if let Some(plan) = analysis::plan(&related, &definitions, &src, interfaces) {
        report["behavior"] = plan;
    }
    let passed = evidence::reported_passes(sample, caller);
    related.extend(affected.iter().cloned());
    report["contracts"] = json!(contracts(
        &cases, &tests, &classes, &related, &marked, &passed, &writers
    )?);
    report["dependencies"] = json!(dependencies);
    if let Some((symbol, _)) = proposal {
        report["preview"] = json!(symbol);
        evidence::link_checks(&mut review.risks, &report, &affected);
        review.attach(&mut report, true);
    }
    report["next"] = json!("Confirm the ranked hypotheses and recheck nearby contracts. Static analysis cannot establish a pass.");
    Ok(report)
}
