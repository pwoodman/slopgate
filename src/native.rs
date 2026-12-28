//! Deliberately narrow replay grammars. Unknown runner formats cannot prove a repair.
use crate::exec::CaseReport;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub fn supported(argv: &[String]) -> bool {
    let mut args: Vec<_> = argv.iter().map(String::as_str).collect();
    if let Some(a) = args.first_mut() {
        *a = crate::exec::binary(argv)
    }
    let local = |s: &str| {
        !s.is_empty()
            && !s.starts_with(['-', '/', '\\', '@'])
            && !s.contains("..")
            && !s.contains([':', '\\'])
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"./_-".contains(&c))
    };
    match args.as_slice() {
        ["node", "--test", "--test-reporter=tap", path] => {
            local(path)
                && crate::engine::is_test_path(path)
                && [".js", ".mjs", ".cjs", ".ts", ".mts", ".cts"]
                    .iter()
                    .any(|ext| path.ends_with(ext))
        }
        ["cargo", "test", "--offline", "--locked", "--test", name] => {
            local(name) && !name.contains(['.', '/'])
        }
        ["go", "test", "-json", "-count=1"] | ["go", "test", "-json", "-count=1", "."] => true,
        ["java", "-ea", file] => local(file) && file.ends_with("Test.java") && !file.contains('/'),
        _ => false,
    }
}
// The JDK does not itself issue a pass count. Limit TAP evidence to a
// straight-line main containing a real, unconditional Java assertion.
pub fn java_assertion(cwd: &std::path::Path, file: &str) -> Option<usize> {
    let source =
        crate::util::read_bytes_limited(&crate::util::resolve_inside(cwd, file).ok()?, 262144)
            .ok()?;
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_java::LANGUAGE.into())
        .ok()?;
    let tree = parser.parse(&source, None)?;
    let root = tree.root_node();
    if root.has_error() {
        return None;
    }
    let mut cursor = root.walk();
    let class = root
        .named_children(&mut cursor)
        .find(|n| n.kind() == "class_declaration")?;
    if class.child_by_field_name("name")?.utf8_text(&source).ok()? != file.strip_suffix(".java")? {
        return None;
    }
    let body = class.child_by_field_name("body")?;
    let mut cursor = body.walk();
    let mut methods = body.named_children(&mut cursor).filter(|n| {
        n.kind() == "method_declaration"
            && n.child_by_field_name("name")
                .and_then(|v| v.utf8_text(&source).ok())
                == Some("main")
    });
    let main = methods.next()?.child_by_field_name("body")?;
    if methods.next().is_some() {
        return None;
    }
    let mut cursor = main.walk();
    let mut assertion = None;
    for statement in main.named_children(&mut cursor) {
        match statement.kind() {
            "assert_statement" if assertion.is_none() => {
                let condition = statement.named_child(0)?;
                if !matches!(
                    condition.kind(),
                    "binary_expression" | "method_invocation" | "unary_expression"
                ) {
                    return None;
                }
                assertion = Some(statement.start_position().row + 1);
            }
            "expression_statement"
            | "line_comment"
            | "block_comment"
            | "local_variable_declaration" => {}
            _ => return None,
        }
    }
    assertion
}

pub fn parse(argv: &[String], out: &[u8], err: &[u8]) -> Option<CaseReport> {
    if !supported(argv) {
        return None;
    }
    let text = std::str::from_utf8(out).ok()?;
    let stderr = std::str::from_utf8(err).ok()?;
    let target = argv.last()?;
    let report = match crate::exec::binary(argv) {
        "go" if stderr.is_empty() => go(text)?,
        "node" if stderr.is_empty() => node(text, target.trim_start_matches("./"))?,
        "cargo" => cargo(text, target)?,
        "java" => java(text, stderr, target)?,
        _ => return None,
    };
    if report.ids.is_empty() || report.ids.iter().collect::<BTreeSet<_>>().len() != report.ids.len()
    {
        return None;
    }
    Some(report)
}
fn node(text: &str, file: &str) -> Option<CaseReport> {
    let mut r = CaseReport::default();
    let mut assertion = false;
    let mut total = None;
    let mut plan = None;
    let mut pending = None;
    for line in text.lines() {
        if let Some(n) = line.strip_prefix("1..") {
            plan = Some(n.parse::<usize>().ok()?);
        }
        if let Some(n) = line.strip_prefix("# tests ") {
            total = Some(n.parse::<usize>().ok()?);
        }
        if line.starts_with("ok ") || line.starts_with("not ok ") {
            let (prefix, name) = line.split_once(" - ")?;
            if prefix.split_whitespace().last()?.parse::<usize>().ok()? != r.ids.len() + 1 {
                return None;
            }
            let id = format!("{file}:{name}");
            r.ids.push(id.clone());
            if name.contains("# SKIP") || name.contains("# TODO") {
                r.skipped += 1
            } else if prefix.starts_with("not ") {
                r.failures += 1;
                pending = Some(id);
                assertion = false;
            } else {
                r.passed.push(id);
                pending = None;
            }
        } else if line.trim() == "failureType: 'testCodeFailure'" {
            assertion = true
        } else if line.trim() == "code: 'ERR_ASSERTION'" && assertion {
            r.assertions.push(pending.take()?);
        } else if line.starts_with("    ok ") || line.starts_with("    not ok ") {
            return None;
        }
    }
    if plan? != r.ids.len() || total? != r.ids.len() {
        return None;
    }
    r.errors = r.failures.checked_sub(r.assertions.len())?;
    r.failures = r.assertions.len();
    Some(r)
}
fn cargo(text: &str, target: &str) -> Option<CaseReport> {
    let mut r = CaseReport::default();
    let mut failed = BTreeSet::new();
    let mut section = None;
    let mut location = false;
    let mut total = None;
    let mut summary = false;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("running ") {
            total = Some(rest.split_whitespace().next()?.parse::<usize>().ok()?);
        }
        if line.starts_with("test result: ") {
            if summary {
                return None;
            }
            summary = true;
        }
        if let Some((name, status)) = line
            .strip_prefix("test ")
            .and_then(|s| s.split_once(" ... "))
        {
            let id = format!("tests/{target}.rs:{name}");
            r.ids.push(id.clone());
            match status {
                "ok" => r.passed.push(id),
                "FAILED" => {
                    failed.insert(name.to_owned());
                }
                s if s.starts_with("ignored") => r.skipped += 1,
                _ => return None,
            }
        } else if let Some(name) = line
            .strip_prefix("---- ")
            .and_then(|s| s.strip_suffix(" stdout ----"))
        {
            section = Some(name);
            location = false;
        } else if line.starts_with("thread '") && line.contains(" panicked at ") {
            location = line
                .replace('\\', "/")
                .contains(&format!(" panicked at tests/{target}.rs:"));
        } else if location && line.starts_with("assertion ") && line.contains("failed") {
            let name = section.take()?;
            if !failed.remove(name) {
                return None;
            }
            r.assertions.push(format!("tests/{target}.rs:{name}"));
            r.failures += 1;
            location = false;
        }
    }
    if !summary || total? != r.ids.len() {
        return None;
    }
    r.errors = failed.len();
    Some(r)
}
fn go(text: &str) -> Option<CaseReport> {
    let mut r = CaseReport::default();
    let mut running = BTreeSet::new();
    let mut diagnostics = BTreeMap::new();
    let mut package = None;
    let mut done = false;
    for line in text.lines() {
        let event: Value = serde_json::from_str(line).ok()?;
        let pkg = event["Package"].as_str()?;
        let action = event["Action"].as_str()?;
        let output = event["Output"].as_str().unwrap_or("");
        if done
            || output.contains("panic:")
            || output.contains("fatal error:")
            || output.trim_end().ends_with("(cached)")
        {
            return None;
        }
        if action == "start" {
            if package.is_some() {
                return None;
            }
            package = Some(pkg.to_owned());
            continue;
        }
        if package.as_deref() != Some(pkg) {
            return None;
        }
        let Some(name) = event["Test"].as_str() else {
            match action {
                "pass" | "fail" => done = true,
                "output" => {}
                _ => return None,
            }
            continue;
        };
        let id = format!("{pkg}:{name}");
        match action {
            "run" => {
                if !running.insert(id.clone()) {
                    return None;
                }
                r.ids.push(id);
            }
            "output" => {
                if let Some((file, msg)) = output.trim().split_once(':') {
                    if file.ends_with("_test.go")
                        && msg.split_once(':').is_some_and(|(n, detail)| {
                            n.parse::<u32>().is_ok()
                                && detail.contains("got")
                                && (detail.contains("want") || detail.contains("expected"))
                        })
                    {
                        diagnostics.insert(id, file.to_string());
                    }
                }
            }
            "pass" | "fail" | "skip" => {
                if !running.remove(&id) {
                    return None;
                }
                match action {
                    "pass" => r.passed.push(id),
                    "skip" => r.skipped += 1,
                    _ => {
                        if let Some(file) = diagnostics.remove(&id) {
                            r.assertions.push(id.clone());
                            r.failures += 1;
                            r.sources.insert(id, file);
                        } else {
                            r.errors += 1
                        }
                    }
                }
            }
            "pause" | "cont" => {}
            _ => return None,
        }
    }
    (done && running.is_empty()).then_some(r)
}
// Single-case JDK source launcher. Require a TAP plan and case name before
// the assertion, then its matching success or an uncaught assertion in main.
fn java(text: &str, err: &str, file: &str) -> Option<CaseReport> {
    let mut lines = text.lines();
    if lines.next()? != "TAP version 13" || lines.next()? != "1..1" {
        return None;
    }
    let name = lines.next()?.strip_prefix("# Subtest: ")?;
    if name.trim().is_empty() {
        return None;
    }
    let id = format!("{file}:{name}");
    let mut r = CaseReport {
        ids: vec![id.clone()],
        ..Default::default()
    };
    match lines.next() {
        Some(line) if line == format!("ok 1 - {name}") && err.is_empty() => r.passed.push(id),
        None if err.lines().next()?.split(':').next()?
            == "Exception in thread \"main\" java.lang.AssertionError"
            && err
                .lines()
                .nth(1)?
                .trim()
                .starts_with(&format!("at {}.main({file}:", file.strip_suffix(".java")?)) =>
        {
            r.assertions.push(id);
            r.failures = 1
        }
        _ => return None,
    }
    lines.next().is_none().then_some(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_duplicate_skipped_and_crashing_cases_are_not_assertions() {
        let node_args = "node --test --test-reporter=tap foo.test.js"
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>();
        assert!(parse(&node_args, b"ok 1 - one\n", b"").is_none());
        assert!(parse(
            &node_args,
            b"ok 1 - one\nok 2 - one\n1..2\n# tests 2\n",
            b""
        )
        .is_none());
        let result=node("not ok 1 - one\n  failureType: 'testCodeFailure'\n  code: 'ERR_TEST_FAILURE'\nok 2 - two # SKIP\n1..2\n# tests 2\n","foo.test.js").unwrap();
        assert_eq!(
            (result.errors, result.skipped, result.assertions.len()),
            (1, 1, 0)
        );
        let result=cargo("running 1 test\ntest price ... FAILED\n---- price stdout ----\nthread 'price' panicked at tests/price.rs:1:1:\nindex out of bounds\ntest result: FAILED. 0 passed; 1 failed;\n","price").unwrap();
        assert_eq!((result.errors, result.failures), (1, 0));
        assert!(go(r#"{"Action":"start","Package":"p"}
{"Action":"output","Package":"p","Output":"panic: failed"}"#)
        .is_none());
        assert!(java(
            "TAP version 13\n1..1\n# Subtest: x\n",
            "Exception in thread \"main\" java.lang.NullPointerException",
            "XTest.java"
        )
        .is_none());
    }
    #[test]
    fn java_print_only_is_not_a_test() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("XTest.java"),r#"class XTest {public static void main(String[] args){System.out.println("assert price()==2;");}}"#).unwrap();
        assert!(java_assertion(tmp.path(), "XTest.java").is_none());
    }
}
