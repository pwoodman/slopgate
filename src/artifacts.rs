//! Normalize fresh JUnit XML and single-target TRX reports to actual test identities.
use crate::exec::CaseReport;
use std::collections::BTreeSet;

pub fn parse(data: &[u8], trx: bool) -> Option<CaseReport> {
    let text = std::str::from_utf8(data)
        .ok()?
        .trim_start_matches('\u{feff}');
    let doc = roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 200_000,
        },
    )
    .ok()?;
    let root = doc.root_element();
    if !matches!(
        (trx, root.tag_name().name()),
        (true, "TestRun") | (false, "testsuite" | "testsuites")
    ) {
        return None;
    }
    let mut cases = CaseReport::default();
    let mut seen = BTreeSet::new();
    for node in root.descendants().filter(|n| {
        n.is_element() && n.tag_name().name() == if trx { "UnitTestResult" } else { "testcase" }
    }) {
        let id = if trx {
            format!(
                "{}:{}",
                node.attribute("testId")?,
                node.attribute("testName")?
            )
        } else {
            format!(
                "{}:{}",
                node.attribute("classname").unwrap_or(""),
                node.attribute("name")?
            )
        };
        if id.len() <= 1 || !seen.insert(id.clone()) {
            return None;
        }
        cases.ids.push(id.clone());
        if trx {
            match node.attribute("outcome")? {
                "Passed" => cases.passed.push(id),
                "Failed" => cases.failures += 1,
                "NotExecuted" => cases.skipped += 1,
                _ => cases.errors += 1,
            }
        } else {
            let outcome = node.children().find(|n| {
                n.is_element()
                    && matches!(
                        n.tag_name().name(),
                        "skipped"
                            | "failure"
                            | "error"
                            | "rerunFailure"
                            | "flakyFailure"
                            | "rerunError"
                            | "flakyError"
                    )
            });
            match outcome.map(|n| n.tag_name().name()) {
                Some("skipped") => cases.skipped += 1,
                Some("failure") => {
                    cases.failures += 1;
                    // Pytest uses <failure> for both assertion mismatches and runtime
                    // exceptions. Require the assertion and its diagnostic together.
                    let failure = outcome?;
                    let message = failure.attribute("message").unwrap_or_default();
                    let assertion = |s: &str| {
                        [
                            "assert ",
                            "AssertionError",
                            "Failed: ",
                            "pytest.fail(",
                            "DID NOT RAISE",
                            "Assertion failed",
                        ]
                        .iter()
                        .any(|p| s.trim_start().starts_with(p))
                    };
                    let detail = failure.text().unwrap_or("");
                    let pytest = assertion(message)
                        && detail
                            .lines()
                            .filter_map(|l| l.trim_start().strip_prefix("E "))
                            .any(assertion);
                    let junit = failure.attribute("type").is_some_and(|t| {
                        t.ends_with("AssertionFailedError")
                            || t.ends_with("ExpectationFailedException")
                            || t.ends_with("AssertionError")
                    });
                    let native = node
                        .children()
                        .filter(|n| n.has_tag_name("system-out"))
                        .filter_map(|n| n.text())
                        .chain([detail])
                        .any(|s| {
                            s.lines().any(|l| {
                                l.contains("Assertion") && l.contains("failed")
                                    || l.contains("FAILED:") && l.contains("REQUIRE")
                            })
                        });
                    if pytest || junit || native {
                        cases.assertions.push(id);
                    }
                }
                Some(_) => cases.errors += 1,
                None if node
                    .attribute("status")
                    .is_some_and(|s| matches!(s, "disabled" | "notrun")) =>
                {
                    cases.skipped += 1
                }
                None => cases.passed.push(id),
            }
        }
    }
    if trx {
        let counters = root
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "Counters")?;
        for (key, count) in [
            ("total", cases.ids.len()),
            ("passed", cases.passed.len()),
            ("failed", cases.failures),
        ] {
            if counters.attribute(key)?.parse::<usize>().ok()? != count {
                return None;
            }
        }
    } else {
        for suite in root
            .descendants()
            .filter(|n| n.has_tag_name("testsuite") || n.has_tag_name("testsuites"))
        {
            for (attr, tag) in [
                ("tests", "testcase"),
                ("errors", "error"),
                ("failures", "failure"),
                ("skipped", "skipped"),
            ] {
                if let Some(total) = suite.attribute(attr) {
                    if total.parse::<usize>().ok()?
                        != suite.descendants().filter(|n| n.has_tag_name(tag)).count()
                    {
                        return None;
                    }
                }
            }
        }
    }
    Some(cases)
}

pub(crate) fn rspec(data: &[u8]) -> Option<CaseReport> {
    let doc: serde_json::Value = serde_json::from_slice(data).ok()?;
    let mut cases = CaseReport::default();
    let mut seen = BTreeSet::new();
    for ex in doc["examples"].as_array()? {
        let id = ex["id"].as_str()?.to_owned();
        if id.is_empty() || !seen.insert(id.clone()) {
            return None;
        }
        cases.ids.push(id.clone());
        match ex["status"].as_str()? {
            "passed" => cases.passed.push(id),
            "pending" => cases.skipped += 1,
            "failed" => {
                if ex["exception"]["class"]
                    .as_str()?
                    .ends_with("ExpectationNotMetError")
                {
                    cases.failures += 1;
                    cases.assertions.push(id)
                } else {
                    cases.errors += 1
                }
            }
            _ => return None,
        }
    }
    let totals = &doc["summary"];
    if totals["example_count"].as_u64()? != cases.ids.len() as u64
        || totals["failure_count"].as_u64()? != (cases.failures + cases.errors) as u64
        || totals["pending_count"].as_u64()? != cases.skipped as u64
        || totals["errors_outside_of_examples_count"]
            .as_u64()
            .unwrap_or(0)
            != 0
    {
        return None;
    }
    Some(cases)
}
pub(crate) fn exunit(data: &[u8]) -> Option<CaseReport> {
    let text = std::str::from_utf8(data).ok()?;
    let summary = regex::Regex::new(r"(?m)^(\d+) tests?, (\d+) failures?\s*$")
        .ok()?
        .captures(text)?;
    let line = regex::Regex::new(r"^\s*\* (test .+) \([\d.]+(?:ms|s)\) \[L\d+\]\s*$").ok()?;
    let failed = regex::Regex::new(r"^\s*\d+\) (test .+) \(([^)]+)\)\s*$").ok()?;
    let mut module = "";
    let mut failures = BTreeSet::new();
    let mut current = None;
    let mut cases = CaseReport::default();
    for l in text.split(['\r', '\n']) {
        if let Some(c) = failed.captures(l) {
            let key = format!("{}:{}", &c[2], &c[1]);
            failures.insert(key.clone());
            current = Some(key);
        } else if let Some(c) = line.captures(l) {
            if module.is_empty() {
                return None;
            }
            cases.ids.push(format!("{module}:{}", &c[1]));
        } else if !l.starts_with(' ') && l.ends_with(".exs)") {
            module = l.split_whitespace().next()?;
        } else if l.contains("Assertion with")
            || l.contains("Expected truthy")
            || l.contains("ExUnit.AssertionError")
            || l.trim_start().starts_with("code:  assert ")
        {
            if let Some(id) = current.take() {
                cases.assertions.push(id);
            }
        }
    }
    if summary[1].parse::<usize>().ok()? != cases.ids.len()
        || summary[2].parse::<usize>().ok()? != failures.len()
        || !failures.iter().all(|id| cases.ids.contains(id))
    {
        return None;
    }
    cases.passed = cases
        .ids
        .iter()
        .filter(|id| !failures.contains(*id))
        .cloned()
        .collect();
    cases.failures = cases.assertions.len();
    cases.errors = failures.len().checked_sub(cases.failures)?;
    Some(cases)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_and_ids_must_reconcile() {
        let xml = r#"<testsuite tests="2" failures="0" skipped="1"><testcase name="a"/><testcase name="b"><skipped/></testcase></testsuite>"#;
        assert_eq!(parse(xml.as_bytes(), false).unwrap().passed.len(), 1);
        for bad in [
            xml.replace("tests=\"2\"", "tests=\"7\""),
            xml.replace("\"b\"", "\"a\""),
            xml.replace("skipped/", "failure/"),
        ] {
            assert!(parse(bad.as_bytes(), false).is_none());
        }
        let trx = r#"<TestRun><Results><UnitTestResult testName="f" testId="t" outcome="Passed"/></Results><ResultSummary><Counters total="1" passed="1" failed="0"/></ResultSummary></TestRun>"#;
        assert_eq!(parse(trx.as_bytes(), true).unwrap().passed.len(), 1);
        assert!(parse(trx.replace("Passed", "Failed").as_bytes(), true).is_none());
    }
}
