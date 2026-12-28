//! Present bounded repair evidence without changing the verdict of any gate.
use crate::engine::clip;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fmt::Write;

/// An absent traceback says nothing about success. Require an unambiguous
/// verbose unittest line naming this module before marking a reported pass.
pub(super) fn reported_passes(sample: &str, caller: &str) -> BTreeSet<String> {
    let module = caller
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(caller)
        .trim_end_matches(".py");
    let mut passed = BTreeSet::new();
    let mut other = BTreeSet::new();
    for line in sample.lines() {
        let Some((head, status)) = line.split_once(") ... ") else {
            continue;
        };
        let Some((method, id)) = head.split_once(" (") else {
            continue;
        };
        let mut parts = id.rsplit('.');
        if parts.next() != Some(method) {
            continue;
        }
        let Some(class) = parts.next() else { continue };
        if parts.next() != Some(module) {
            continue;
        }
        let case = format!("{class}.{method}");
        if status == "ok" && passed.insert(case.clone()) {
            continue;
        }
        other.insert(case);
    }
    passed.retain(|name| !other.contains(name));
    passed
}

fn relevant(kind: &str, concern: &str) -> bool {
    match kind {
        "exception_type" | "exception_payload" => concern.starts_with("exception"),
        "validation" | "mutation_order" => {
            concern.starts_with("exception") || concern == "post_failure"
        }
        "stored_key" | "state" | "ordering" => matches!(concern, "output" | "post_failure"),
        "constant_return" | "missing_return" | "output" => {
            matches!(concern, "output" | "boundary" | "post_failure")
        }
        "boundary" | "normalization" => true,
        _ => false,
    }
}

pub(super) fn link_checks(risks: &mut [Value], report: &Value, affected: &BTreeSet<String>) {
    for risk in risks {
        let kind = risk["kind"].as_str().unwrap_or_default();
        let mut candidates: Vec<_> = report["contracts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| relevant(kind, c["concern"].as_str().unwrap_or_default()))
            .filter(|c| {
                c["symbols"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .any(|s| affected.contains(s))
            })
            .collect();
        candidates.sort_by_key(|c| {
            (
                c["reported_pass"] != true,
                c["concern"] != kind,
                c["in_traceback"] == true,
            )
        });
        if let Some(check) = candidates.first() {
            risk["recheck"] = json!({"case":check["case"], "line":check["line"],
                "reported_pass":check["reported_pass"] == true});
        }
    }
}

fn rows<'a>(report: &'a Value, key: &str) -> &'a [Value] {
    report[key]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn retain_first(report: &mut Value, key: &str, count: usize) {
    if let Some(items) = report.get_mut(key).and_then(Value::as_array_mut) {
        items.truncate(count);
    }
}

/// Keep the failing check and a neighboring contract even if the failed test
/// contains a long sequence of assertions. Full mode bypasses this projection.
pub(super) fn compact(report: &mut Value) {
    if let Some(plan) = report.get_mut("behavior") {
        retain_first(plan, "shared_state", 2);
        retain_first(plan, "effects", 3);
        retain_first(plan, "interfaces", 3);
        retain_first(plan, "mapping_sites", 3);
    }
    let multiple = rows(report, "cases").len() > 1;
    retain_first(report, "cases", if multiple { 2 } else { 1 });
    for case in report["cases"].as_array_mut().into_iter().flatten() {
        if let Some(example) = case["public_example"].as_str() {
            case["public_example"] = json!(clip(example, 220));
        }
    }
    retain_first(report, "candidates", if multiple { 4 } else { 3 });
    retain_first(report, "dependencies", 3);
    let exception = rows(report, "contracts").iter().any(|c| {
        c["at_failure"] == true
            && c["concern"]
                .as_str()
                .is_some_and(|k| k.starts_with("exception"))
    });
    for dependency in report["dependencies"].as_array_mut().into_iter().flatten() {
        retain_first(dependency, "calls", 2);
        if let Some(flow) = dependency["flow"].as_array_mut() {
            flow.sort_by_key(|row| match row["kind"].as_str() {
                Some("raise") if exception => 0,
                Some("condition") => 1,
                Some("write" | "call") => 2,
                Some("output") => 3,
                _ => 4,
            });
            flow.truncate(2);
            flow.sort_by_key(|row| row["line"].as_u64());
        }
    }
    if let Some(checks) = report["contracts"].as_array_mut() {
        if let Some(i) = checks.iter().position(|c| c["in_traceback"] == false) {
            if i > 1 {
                checks.swap(1, i);
            }
        }
        checks.truncate(4);
    }
    let risk_count = rows(report, "regression_risks").len();
    if risk_count > 3 {
        report["omitted_risks"] = json!(risk_count - 3);
        retain_first(report, "regression_risks", 3);
    }
    report["next"] = json!("Use full=true for more context. Confirm static hypotheses with tests.");
    // Discard secondary context before primary evidence. Keep identifiers and
    // hashes intact even if unusually long paths exceed the soft byte budget.
    for (key, count) in [
        ("cases", 1),
        ("dependencies", 2),
        ("contracts", 3),
        ("candidates", 2),
        ("dependencies", 1),
        ("contracts", 2),
    ] {
        if report.to_string().len() <= 3200 {
            break;
        }
        retain_first(report, key, count);
    }
}

/// Retain the primary failure, the first neighboring contract, and all
/// safety warnings. Omit excerpts and secondary data the caller can request.
pub(super) fn minimal(report: &mut Value) {
    if let Some(plan) = report.get_mut("behavior") {
        retain_first(plan, "shared_state", 1);
        retain_first(plan, "effects", 2);
        retain_first(plan, "interfaces", 2);
        retain_first(plan, "mapping_sites", 2);
        retain_first(plan, "terminal_candidates", 2);
        retain_first(plan, "checks", 3);
    }
    retain_first(report, "cases", 1);
    retain_first(report, "candidates", 2);
    retain_first(report, "contracts", 2);
    retain_first(report, "dependencies", 2);
    for case in report["cases"].as_array_mut().into_iter().flatten() {
        if let Some(obj) = case.as_object_mut() {
            obj.remove("public_example");
        }
    }
    for dep in report["dependencies"].as_array_mut().into_iter().flatten() {
        if let Some(obj) = dep.as_object_mut() {
            obj.remove("flow");
        }
    }
    for candidate in report["candidates"].as_array_mut().into_iter().flatten() {
        if let Some(obj) = candidate.as_object_mut() {
            obj.remove("signature");
        }
    }
    report["next"] = json!("Use detail=focused for excerpts or full=true for all evidence.");
}

pub(crate) fn render_risks(body: &Value) -> String {
    let mut text = String::new();
    for row in rows(body, "regression_risks") {
        let _ = write!(
            text,
            "\nPossible regression in {} at {}:{} — {}",
            row["symbol"].as_str().unwrap_or_default(),
            row["path"].as_str().unwrap_or_default(),
            row["line"],
            row["check"].as_str().unwrap_or_default()
        );
        if let Some(case) = row["recheck"]["case"].as_str() {
            let _ = write!(text, " Recheck {case} at line {}.", row["recheck"]["line"]);
            if row["recheck"]["reported_pass"] == true {
                text.push_str(" Reported passing.");
            }
        }
    }
    if let Some(count) = body["omitted_risks"].as_u64() {
        let _ = write!(text, "\n{count} additional possible risks omitted.");
    }
    text
}

pub(crate) fn render(body: &Value) -> String {
    let mut text = format!(
        "Static repair suggestions for {} expected_hash={}",
        body["target"].as_str().unwrap_or_default(),
        body["expected_hash"].as_str().unwrap_or_default()
    );
    if let Some(symbol) = body["preview"].as_str() {
        let _ = write!(text, "\nRead-only preview of {symbol}.");
        if let Some(scores) = body.get("symbol_health") {
            let _ = write!(text, "\nSymbol health {scores}");
        }
    }
    if let Some(note) = body["scope_note"].as_str() {
        let _ = write!(text, "\n{note}");
    }
    for case in rows(body, "cases") {
        let _ = write!(
            text,
            "\n{}:{} {}",
            case["case"].as_str().unwrap_or_default(),
            case["line"],
            case["reported"].as_str().unwrap_or_default()
        );
    }
    if rows(body, "cases").is_empty() && body["preview"].is_null() {
        if let Some(next) = body["diagnosis"]["next"].as_str() {
            let _ = write!(text, "\n{next}");
        }
    }
    for candidate in rows(body, "candidates") {
        let _ = write!(
            text,
            "\n{}:{} ({})",
            candidate["symbol"].as_str().unwrap_or_default(),
            candidate["line"],
            candidate["reason"].as_str().unwrap_or_default()
        );
        if let Some(dep) = rows(body, "dependencies")
            .iter()
            .find(|d| d["symbol"] == candidate["symbol"])
        {
            for call in rows(dep, "calls") {
                let _ = write!(
                    text,
                    " calls {}",
                    call["symbol"].as_str().unwrap_or_default()
                );
            }
            for step in rows(dep, "flow") {
                let _ = write!(
                    text,
                    "\n  {} {}",
                    step["line"],
                    step["source"].as_str().unwrap_or_default()
                );
            }
        }
    }
    for check in rows(body, "contracts") {
        let status = if check["at_failure"] == true {
            "Failing"
        } else if check["reported_pass"] == true {
            "Reported passing"
        } else {
            "Related"
        };
        let _ = write!(
            text,
            "\n{status} {} {}:{} {}",
            check["concern"].as_str().unwrap_or_default(),
            check["case"].as_str().unwrap_or_default(),
            check["line"],
            check["source"].as_str().unwrap_or_default()
        );
    }
    for edge in rows(&body["behavior"], "interfaces") {
        let _ = write!(
            text,
            "\n{} -> {} at line {} {}",
            edge["from"], edge["to"], edge["line"], edge["signature"]
        );
    }
    for edge in rows(&body["behavior"], "shared_state") {
        let _ = write!(
            text,
            "\n{} writers {} observers {}",
            edge["field"], edge["writers"], edge["observers"]
        );
    }
    for check in rows(&body["behavior"], "checks")
        .iter()
        .filter_map(Value::as_str)
    {
        let _ = write!(text, "\n{check}");
    }
    text.push_str(&render_risks(body));
    for link in rows(body, "call_sites").iter().filter_map(Value::as_str) {
        let _ = write!(text, "\n{link}");
    }
    for file in rows(body, "related_versions") {
        let _ = write!(
            text,
            "\n{} expected_hash={}",
            file["path"].as_str().unwrap_or_default(),
            file["expected_hash"].as_str().unwrap_or_default()
        );
    }
    if let Some(calls) = body.get("unresolved_local_calls") {
        let _ = write!(text, "\nCheck unresolved local calls {calls}.");
    }
    let _ = write!(text, "\n{}", body["next"].as_str().unwrap_or_default());
    text
}
