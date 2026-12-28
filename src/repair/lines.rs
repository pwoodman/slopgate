//! One hash-bound transaction over original Python line numbers.
use super::*;

pub(super) fn first_statement(node: Node<'_>) -> Option<u32> {
    if node.kind() != "function_definition" {
        return None;
    }
    let block = node.child_by_field_name("body")?;
    let mut cursor = block.walk();
    let mut statements = block
        .named_children(&mut cursor)
        .filter(|s| s.kind() != "comment");
    let first = statements.next()?;
    let first = if first.kind() == "expression_statement"
        && first
            .named_child(0)
            .is_some_and(|v| matches!(v.kind(), "string" | "concatenated_string"))
    {
        statements.next()?
    } else {
        first
    };
    let mut cursor = node.walk();
    let colon = node.children(&mut cursor).find(|s| s.kind() == ":")?;
    (first.start_position().row > colon.end_position().row)
        .then_some(first.start_position().row as u32 + 1)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RangeEdit {
    symbol: Option<String>,
    line: usize,
    end: Option<usize>,
    body: String,
}

// A nested function can share source lines with its parent. Inference must
// never choose either owner on the caller's behalf in that case.
fn infer_symbol(root: Node<'_>, src: &str, line: usize, end: usize) -> Result<String> {
    let mut owners = functions(root, src).into_iter().filter(|(_, node)| {
        first_statement(*node).is_some_and(|first| first as usize <= line)
            && end <= node.end_position().row + 1
    });
    let Some((name, _)) = owners.next() else {
        return Err(error("Choose a numbered statement inside one function body. Inspect body_ranges for the current version."));
    };
    if owners.next().is_some() {
        return Err(error(
            "Overlapping function bodies. Supply the exact qualified symbol from body_ranges.",
        ));
    }
    Ok(name)
}

// Tree-sitter can recover invalid indentation without marking an error node.
// Parse the complete candidate independently, before opening a write transaction.
pub(super) fn check_python(src: &str) -> Result<()> {
    ruff_python_parser::parse_module(src).map_err(|err| {
        let offset = usize::from(err.location.start());
        let line = 1 + memchr::memchr_iter(b'\n', &src.as_bytes()[..offset]).count();
        error(&format!(
            "Invalid Python at candidate line {line}: {}. Check indentation and the complete statement range. Nothing was saved.",
            err.error
        ))
    })?;
    Ok(())
}

pub(crate) fn apply(engine: &Engine, path: &str, hash: &str, input: &Value) -> Result<Value> {
    if language(path) != Some("python") {
        return Err(error("Line repairs require a Python source file."));
    }
    let source = read(engine, path)?;
    if !util::hash_eq(hash, &util::sha256_hex(source.as_bytes())) {
        return Err(SgError::fail(
            "hash_conflict",
            "Inspect the current source before editing.",
        ));
    }
    let invariants = input["invariants_to_preserve"]
        .as_array()
        .ok_or_else(|| error("State the existing behavior to preserve."))?;
    if invariants.is_empty()
        || invariants
            .iter()
            .any(|v| v.as_str().unwrap_or("").trim().len() < 4)
    {
        return Err(error("Describe each invariant in concrete terms."));
    }
    let reason = input.get("refactor_reason").and_then(Value::as_str);
    let edits: Vec<RangeEdit> = serde_json::from_value(input["edits"].clone())
        .map_err(|_| error("Expected scoped Python line edits."))?;
    let updated = prepare(&source, edits, reason.is_some_and(|s| s.trim().len() >= 12))?;
    let mut result = if let Some(spec) = input.get("stage") {
        let stage = serde_json::from_value(spec.clone())
            .map_err(|_| error("Expected a fixed suite and versioned inputs."))?;
        engine.stage_python(path, &source, &updated, hash, &stage)?
    } else {
        engine.patch_exact(path, &source, &updated, hash, false, None)?
    };
    result["invariant_count"] = json!(invariants.len());
    Ok(result)
}

fn prepare(src: &str, mut edits: Vec<RangeEdit>, approved: bool) -> Result<String> {
    let tree = parse(src)?;
    let root = tree.root_node();
    let lines: Vec<_> = src.lines().collect();
    let mut offsets = vec![0];
    offsets.extend(src.match_indices('\n').map(|(i, _)| i + 1));
    let mut ranges = BTreeMap::new();
    let mut cost = 0;
    let mut previous = 0;
    let mut next = String::new();
    let mut cursor = 0;
    let mut changes = Vec::new();
    edits.sort_by_key(|e| e.line);
    for edit in edits {
        let start = edit.line;
        let end = edit.end.unwrap_or(start);
        let symbol = match edit.symbol {
            Some(name) => name,
            None => infer_symbol(root, src, start, end)?,
        };
        let old = unique(root, src, &symbol)?;
        let first = first_statement(old)
            .ok_or_else(|| error("Choose a multiline function with executable statements."))?
            as usize;
        let last = old.end_position().row + 1;
        if start < first || end < start || end > last || end > lines.len() {
            return Err(error(&format!("{symbol}: choose statement lines {first}..{last}. Leave the declaration and docstring intact.")));
        }
        if start <= previous {
            return Err(error("Overlapping ranges. Use disjoint original lines."));
        }
        previous = end;
        let anchor = lines[start - 1];
        let prefix = &anchor[..anchor.len() - anchor.trim_start_matches([' ', '\t']).len()];
        if anchor.trim().is_empty()
            || prefix.len() <= old.start_position().column
            || lines[start - 1..end]
                .iter()
                .any(|s| !s.trim().is_empty() && !s.starts_with(prefix))
        {
            return Err(error(
                "Start on an indented statement at the outermost level of this range.",
            ));
        }
        let raw = edit.body.replace("\r\n", "\n");
        if raw.contains('\r') || raw.trim().is_empty() || raw.starts_with([' ', '\t', '\n']) {
            return Err(error(
                "Start with an unindented statement. Indent nested lines relative to it.",
            ));
        }
        let code = raw.trim_end();
        let removed = end - start + 1;
        cost += removed + raw.split('\n').count();
        let count = ranges.entry(symbol).or_insert(0);
        *count += removed;
        if cost > 120 || (!approved && (cost > 30 || (last > first && *count == last - first + 1)))
        {
            return Err(error("Narrow the edit. Whole multi-line bodies and more than 30 removed plus supplied lines require a refactor reason. Maximum 120."));
        }
        if start == end && anchor.trim_end().ends_with(':') && !code.ends_with(':') {
            let mut stop = start;
            for row in &lines[start..last] {
                if !row.trim().is_empty()
                    && (!row.starts_with(prefix) || !row[prefix.len()..].starts_with([' ', '\t']))
                {
                    break;
                }
                stop += 1;
            }
            if stop > start {
                return Err(error(&format!("Line {start} has an existing suite through {stop}. Set end={stop} to replace it, or change just the condition.")));
            }
        }
        let eol = if src.contains("\r\n") { "\r\n" } else { "\n" };
        let replacement = code
            .lines()
            .map(|s| {
                if s.is_empty() {
                    String::new()
                } else {
                    format!("{prefix}{s}")
                }
            })
            .collect::<Vec<_>>()
            .join(eol);
        let begin = offsets[start - 1];
        let finish = (offsets[end - 1] + lines[end - 1].len()).min(old.end_byte());
        if src[begin..finish] == replacement {
            return Err(error(&format!(
                "No change at line {start}. Omit unchanged lines."
            )));
        }
        next.push_str(&src[cursor..begin]);
        next.push_str(&replacement);
        changes.push((
            finish,
            replacement.len() as isize - (finish - begin) as isize,
        ));
        cursor = finish;
    }
    next.push_str(&src[cursor..]);
    check_python(&next)?;
    let updated = parse(&next)?;
    let shifted = |pos: usize| {
        pos.wrapping_add_signed(
            changes
                .iter()
                .filter(|(stop, _)| *stop <= pos)
                .map(|(_, delta)| *delta)
                .sum(),
        )
    };
    for symbol in ranges.keys() {
        let old = unique(root, src, symbol)?;
        let new = unique(updated.root_node(), &next, symbol)?;
        if new.start_byte() != shifted(old.start_byte())
            || new.end_byte() != shifted(old.end_byte())
            || signature(src, old)? != signature(&next, new)?
        {
            return Err(error(
                "Keep the complete edit inside the selected function.",
            ));
        }
    }
    // Retain existing local definitions and imports without authorizing new ones.
    let protected = |node, text: &str| -> Result<Vec<String>> {
        let mut entries = Vec::new();
        walk(node, |n| {
            match n.kind() {
                "function_definition" | "class_definition" => {
                    entries.push(signature(text, n)?.to_owned())
                }
                "import_statement" | "import_from_statement" | "decorator" => {
                    entries.push(text[n.byte_range()].to_owned())
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(entries)
    };
    if protected(root, src)? != protected(updated.root_node(), &next)? {
        return Err(error("Preserve declarations, decorators and imports."));
    }
    Ok(next)
}
