use serde_json::{json, Value};
use slopgate::{engine::Engine, mcp};
use std::fs;

fn start(files: &[(&str, &str)]) -> (tempfile::TempDir, Engine) {
    let root = tempfile::tempdir().unwrap();
    for (name, text) in files {
        fs::write(root.path().join(name), text).unwrap();
    }
    let e = Engine::open(root.path().into()).unwrap();
    e.begin(
        "repair",
        vec!["compatibility".into()],
        vec!["tests".into()],
        files.iter().map(|x| x.0.to_string()).collect(),
        "baseline",
        None,
    )
    .unwrap();
    (root, e)
}

#[test]
fn change_review_prioritizes_the_task_delta_without_issuing_evidence() {
    let (tmp, e) = start(&[
        ("auth.py", "enabled = True\n"),
        ("a.py", "value = 1\n"),
        ("rate.py", "RATE = 1\n"),
        ("cart.py", "from rate import RATE\n"),
        ("test_rate.py", "from rate import RATE\nassert RATE == 1\n"),
    ]);
    let p = tmp.path();
    assert_eq!(e.probe("change_review", "").unwrap()["changed_files"], 0);
    fs::write(p.join("a.py"), "value = 2\n").unwrap();
    fs::write(p.join("rate.py"), "RATE = 2\n").unwrap();
    let request = json!({"id":1,"jsonrpc":"2.0","method":"tools/call","params":{
        "name":"probe","arguments":{"kind":"change_review"}
    }});
    let reply: Value =
        serde_json::from_str(&mcp::handle_line(&e, &request.to_string(), true).unwrap()).unwrap();
    let review = &reply["result"]["structuredContent"];
    assert_eq!(review["changed_files"], 2, "{reply}");
    let first = &review["review_first"][0];
    assert_eq!(first["path"], "rate.py");
    assert_eq!(first["links"]["importers"], json!(["cart.py"]));
    assert_eq!(first["links"]["related_tests"], json!(["test_rate.py"]));
    assert_eq!(first["links"]["related_test_count"], 1);
    fs::write(p.join("auth.py"), "enabled = False\n").unwrap();
    fs::write(p.join("extra.py"), "value = 3\n").unwrap();
    let updated = e.probe("change_review", "").unwrap();
    assert_eq!(updated["review_first"][0]["path"], "auth.py");
    assert_eq!(updated["outside_scope"], 1);
    assert_eq!(updated["evidence"]["accepted_suites"], 0);
    assert_eq!(updated["advisory_only"], true);
    assert!(updated.get("status").is_none());
    assert!(
        slopgate::evidence::for_task(p, updated["task_id"].as_str().unwrap())
            .unwrap()
            .is_empty()
    );
    let single = e.probe("change_review", "extra.py").unwrap();
    assert_eq!(single["changed_files"], 4);
    assert_eq!(single["review_first"].as_array().unwrap().len(), 1);
    assert_eq!(single["review_first"][0]["change"], "added");
    assert_eq!(single["review_first"][0]["outside_scope"], true);
    assert_eq!(
        e.probe("change_review", ".").unwrap()["review_first"],
        updated["review_first"]
    );
    assert!(e.probe("change_review", "../escape").is_err());
}

#[test]
fn change_review_exposes_test_drift_and_bounds_the_list() {
    let (tmp, e) = start(&[(
        "test_post.py",
        "def test_post():\n    assert post(280)\n    assert not post(281)\n",
    )]);
    let file = tmp.path().join("test_post.py");
    fs::write(
        &file,
        "@pytest.mark.skip\ndef test_post():\n    assert MAX_CHARS == 280\n",
    )
    .unwrap();
    let review = e.probe("change_review", "").unwrap();
    let counts = &review["review_first"][0]["test_counts"];
    assert_eq!(counts["assertions_before"], 2);
    assert_eq!(counts["assertions_now"], 1);
    assert_eq!(counts["disabled_now"], 1);
    assert_eq!(counts["constant_assertion_line"], 3);
    fs::remove_file(file).unwrap();
    for i in 0..9 {
        fs::write(tmp.path().join(format!("new{i}.py")), "x = 1\n").unwrap();
    }
    let all = e.probe("change_review", "").unwrap();
    assert_eq!(all["omitted_matches"], 2);
    let single = e.probe("change_review", "test_post.py").unwrap();
    assert_eq!(single["review_first"][0]["change"], "left_index");
    assert!(single["review_first"][0]["links"].is_null());
}

#[test]
fn constant_review_distinguishes_behavior_and_quoted_examples() {
    let (tmp, e) = start(&[("test_post.py", "pass\n")]);
    for (path, text, expected) in [
        (
            "test_post.py",
            "assert MAX_CHARS == 280  # boundary\n",
            true,
        ),
        ("post.test.ts", "expect(MAX_CHARS).toBe(280);\n", true),
        (
            "post_test.rs",
            "fn check() {\n    assert_eq!(MAX_CHARS, 280);\n}\n",
            true,
        ),
        ("test_post.py", "assert accepts(MAX_CHARS) == 1\n", false),
        ("test_post.py", "assert MAX_CHARS == 560 // 2\n", false),
        (
            "test_post.py",
            "example = '''\nassert MAX_CHARS == 280\n'''\n",
            false,
        ),
        (
            "post.test.ts",
            "/*\nexpect(MAX_CHARS).toBe(280);\n*/\n",
            false,
        ),
        ("post.py", "assert MAX_CHARS == 280\n", false),
    ] {
        fs::write(tmp.path().join(path), text).unwrap();
        let report = e.probe("review", path).unwrap();
        let flagged = report["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|hit| hit["check"] == "constant_assertion");
        assert_eq!(flagged, expected, "{path} {text}");
    }
}

#[test]
fn history_replaces_retries_and_compares_distinct_tasks() {
    let (tmp, e) = start(&[("api.py", "def price(x):\n    return x\n")]);
    let first = e.record_review().unwrap();
    assert_eq!(first["recorded_tasks"], 1);
    assert!(first["latest_delta"].is_null());
    assert_eq!(e.record_review().unwrap()["recorded_tasks"], 1);
    e.begin(
        "extend",
        vec!["price".into()],
        vec!["edge cases".into()],
        vec!["api.py".into()],
        "baseline",
        None,
    )
    .unwrap();
    let body = "    if amount < 0:\n        return 0\n    if amount > 100:\n        return 100\n    return amount\n";
    fs::write(
        tmp.path().join("api.py"),
        format!("def price(amount):\n{body}\ndef copy(amount):\n{body}"),
    )
    .unwrap();
    let request = json!({"id":1,"jsonrpc":"2.0","method":"tools/call","params":{
        "name":"record_review","arguments":{}
    }});
    let reply: Value =
        serde_json::from_str(&mcp::handle_line(&e, &request.to_string(), true).unwrap()).unwrap();
    let recorded = &reply["result"]["structuredContent"];
    assert_eq!(recorded["latest_delta"]["max_branches"], 2, "{reply}");
    assert_eq!(recorded["latest_delta"]["duplicate_bodies"], 1);
    let restarted = Engine::open(tmp.path().into()).unwrap();
    let history = restarted.probe("review_history", "").unwrap();
    assert_eq!(history["samples"].as_array().unwrap().len(), 2);
    fs::write(tmp.path().join("api.py"), "def bad(:\n").unwrap();
    let partial = restarted.record_review().unwrap();
    assert_eq!(partial["recorded_tasks"], 2);
    assert!(partial["latest_delta"].is_null());
    assert_eq!(partial["recorded"]["metrics"]["skipped"], 1);
}

#[test]
fn deletion_review_masks_strings_and_comments_and_preserves_locations() {
    let (tmp, e) = start(&[("api.py", "pass\n"), ("setup.sql", "SELECT 1;\n")]);
    fs::write(
        tmp.path().join("api.py"),
        "example = 'shutil.rmtree(path)'\n# os.remove(path)\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join("setup.sql"),
        "-- DROP TABLE a;\nSELECT 'TRUNCATE b';\nDELETE FROM c;\n",
    )
    .unwrap();
    let report = e.probe("change_review", "").unwrap();
    assert_eq!(report["files_with_deletion_signals"], 1);
    assert_eq!(
        report["review_first"][0]["destructive_operations"],
        json!([{"kind":"sql_delete","line":3}])
    );
    fs::write(
        tmp.path().join("api.py"),
        "import shutil\nshutil.rmtree(path)\n",
    )
    .unwrap();
    let report = e.probe("change_review", "api.py").unwrap();
    assert_eq!(
        report["review_first"][0]["destructive_operations"][0]["kind"],
        "directory_delete"
    );
}

#[test]
fn behavioral_score_discloses_its_signals() {
    let (tmp, e) = start(&[("test_price.py", "assert LIMIT == 4\n")]);
    let constant = e.probe("review", "test_price.py").unwrap();
    assert_eq!(constant["test_quality"]["score"], 0);
    let file = tmp.path().join("test_price.py");
    fs::write(&file, "assert True\nassert value == value\n").unwrap();
    assert_eq!(
        e.probe("review", "test_price.py").unwrap()["test_quality"]["score"],
        0
    );
    fs::write(&file, "def test_negative():\n    assert price(-1) == 0\n").unwrap();
    let good = e.probe("change_review", "").unwrap();
    assert_eq!(
        good["review_first"][0]["test_counts"]["quality"]["score"],
        5
    );
    fs::write(
        &file,
        "a = Mock()\nb = Mock()\nc = Mock()\nassert inspect.getsource(price)\n",
    )
    .unwrap();
    let weak = e.probe("review", "test_price.py").unwrap();
    let concerns = weak["test_quality"]["concerns"].as_array().unwrap();
    assert!(concerns.contains(&json!("multiple_mocks")));
    assert!(concerns.contains(&json!("source_inspection")));
}

#[test]
fn changed_signature_blocker_survives_partial_checks_and_restart() {
    let (tmp, e) = start(&[
        ("api.py", "def cost(x):\n    return x\n"),
        ("use.py", "from api import cost\ncost(2)\n"),
        ("other.py", "value=1\n"),
    ]);
    let changed = "def cost(x, y):\n    return x+y\n";
    fs::write(tmp.path().join("api.py"), changed).unwrap();
    let check = e.verify(None).unwrap();
    assert_eq!(check["status"], "FAIL");
    assert_eq!(check["rules_cached"], false);
    let finding = check["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["slug"] == "contract_change")
        .unwrap();
    assert_eq!(finding["path"], "use.py");
    assert_eq!(finding["source"]["excerpt"], "cost(2)");
    let r = e.verify(None).unwrap();
    assert_eq!(r["rules_cached"], true);
    assert_ne!(r["evidence"], check["evidence"]);
    let partial = e.verify(Some("other.py")).unwrap();
    assert!(partial["review"]["not_rechecked"].as_u64().unwrap() >= 1);
    let e = Engine::open(tmp.path().into()).unwrap();
    let repeated = e.verify(None).unwrap();
    assert_eq!(repeated["review"]["stalled"], true);
    assert!(e.finish().is_err());
    fs::write(
        tmp.path().join("api.py"),
        "def cost(x, y=0):\n    return x+y\n",
    )
    .unwrap();
    let repaired = e.verify(None).unwrap();
    assert_eq!(repaired["rules_cached"], false);
    assert_eq!(repaired["review"]["stalled"], false);
    assert!(!repaired["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["slug"] == "contract_change"));
}

#[test]
fn schema_changes_are_checked_against_the_captured_version() {
    let (tmp, e) = start(&[(
        "api.schema.json",
        r#"{"properties":{"a":{"type":"string"}}}"#,
    )]);
    let file = tmp.path().join("api.schema.json");
    fs::write(
        &file,
        r#"{"properties":{"a":{"type":"string"},"b":{"type":"number"}}}"#,
    )
    .unwrap();
    let has_contract = |v: &Value| {
        v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["slug"] == "contract_change")
    };
    assert!(!has_contract(&e.verify(None).unwrap()));
    for raw in [
        r#"{"properties":{}}"#,
        r#"{"properties":{"a":{"type":"integer"}}}"#,
        r#"{"properties":{"a":{"type":"string"}},"required":["a"]}"#,
    ] {
        fs::write(&file, raw).unwrap();
        assert!(has_contract(&e.verify(None).unwrap()));
    }
}

#[test]
fn signature_outline_preserves_line_numbers_and_excludes_bodies() {
    let (_root, e) = start(&[(
        "api.py",
        "def one(x):\n    return x+555\n\ndef two():\n    return 888\n",
    )]);
    let req = json!({"id":1,"jsonrpc":"2.0","method":"tools/call","params":{"name":"inspect","arguments":{"path":"api.py","outline":true}}});
    let result: Value =
        serde_json::from_str(&mcp::handle_line(&e, &req.to_string(), true).unwrap()).unwrap();
    let map = result["result"]["structuredContent"]["outline"]
        .as_str()
        .unwrap();
    assert!(
        map.contains("1-2") && map.contains("4-5") && map.contains("two"),
        "{map}"
    );
    assert!(!map.contains("555") && !map.contains("888"));
}

#[test]
fn exploration_outlines_multiple_files_and_hands_off_to_guarded_edits() {
    let (root, e) = start(&[
        ("api.py", "def cost(x):\n    return x + 555\n"),
        ("caller.py", "def total(x):\n    return x + 888\n"),
    ]);
    let call = |args: Value| -> Value {
        let request = json!({"id":1,"jsonrpc":"2.0","method":"tools/call","params":{"name":"inspect","arguments":args}});
        serde_json::from_str::<Value>(&mcp::handle_line(&e, &request.to_string(), true).unwrap())
            .unwrap()["result"]
            .clone()
    };
    let result = call(json!({"path":"api.py","outline":true,"also":["caller.py","missing.py"]}));
    let body = &result["structuredContent"];
    assert!(body["outline"].as_str().unwrap().contains("cost"));
    assert!(body["related"][0]["outline"]
        .as_str()
        .unwrap()
        .contains("total"));
    assert_eq!(body["related"][1]["path"], "missing.py");
    assert!(body["related"][1]["code"].is_string());
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("caller.py") && text.contains("missing.py"));
    assert!(!text.contains("555") && !text.contains("888"));
    assert!(body["expected_hash"].is_null());
    let exact = call(json!({"path":"api.py","symbol":"cost"}));
    assert!(exact["structuredContent"]["text"]
        .as_str()
        .unwrap()
        .contains("555"));
    let hash = exact["structuredContent"]["expected_hash"]
        .as_str()
        .unwrap();
    fs::write(
        root.path().join("api.py"),
        "def cost(x):\n    return x + 777\n",
    )
    .unwrap();
    let patch = json!({"id":2,"jsonrpc":"2.0","method":"tools/call","params":{"name":"patch_exact","arguments":{"path":"api.py","expected_hash":hash,"search":"555","replace":"1"}}});
    let response: Value =
        serde_json::from_str(&mcp::handle_line(&e, &patch.to_string(), true).unwrap()).unwrap();
    assert_eq!(response["result"]["isError"], true);
    assert!(fs::read_to_string(root.path().join("api.py"))
        .unwrap()
        .contains("777"));
    assert_eq!(
        call(json!({"path":"api.py","outline":true,"also":["api.py"]}))["isError"],
        true
    );
    assert_eq!(
        call(json!({"path":"api.py","outline":true,"symbol":"cost"}))["isError"],
        true
    );
}

#[test]
fn truncated_exploration_is_visible_in_text_and_structured_output() {
    let source = (0..100)
        .map(|i| format!("def function_{i:03}(argument):\n    return argument\n\n"))
        .collect::<String>();
    let (_root, e) = start(&[("many.py", &source)]);
    let request = json!({"id":1,"jsonrpc":"2.0","method":"tools/call","params":{"name":"inspect","arguments":{"path":"many.py","outline":true}}});
    let response: Value =
        serde_json::from_str(&mcp::handle_line(&e, &request.to_string(), true).unwrap()).unwrap();
    assert_eq!(response["result"]["structuredContent"]["truncated"], true);
    assert!(response["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("outline truncated"));
}

#[test]
fn exploration_discloses_possible_same_line_code() {
    let (_root, e) = start(&[("inline.py", "def one(): return 987654\n")]);
    let req = json!({"id":1,"jsonrpc":"2.0","method":"tools/call","params":{"name":"inspect","arguments":{"path":"inline.py","outline":true}}});
    let response: Value =
        serde_json::from_str(&mcp::handle_line(&e, &req.to_string(), true).unwrap()).unwrap();
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("may include same-line code"));
    assert!(text.contains("987654"));
}

#[test]
fn exploration_can_reduce_visible_bytes_for_body_heavy_files() {
    let source = format!(
        "def work(x):\n{}    return x\n",
        "    x += 123456789\n".repeat(100)
    );
    let (_root, e) = start(&[("one.py", &source), ("two.py", &source)]);
    let text = |outline: bool| -> String {
        let request = json!({"id":1,"jsonrpc":"2.0","method":"tools/call","params":{"name":"inspect","arguments":{"path":"one.py","also":["two.py"],"outline":outline}}});
        let reply: Value =
            serde_json::from_str(&mcp::handle_line(&e, &request.to_string(), true).unwrap())
                .unwrap();
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let outline = text(true);
    let ordinary = text(false);
    assert!(outline.contains("work") && !outline.contains("123456789"));
    assert!(ordinary.contains("123456789"));
    assert!(outline.len() < ordinary.len());
}

#[test]
fn strict_unittest_reports_executed_and_missed_changed_lines() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("calc.py");
    let test = root.path().join("test_calc.py");
    fs::write(&file, "def sign(x):\n    return 1\n").unwrap();
    fs::write(&test, "import unittest\n").unwrap();
    let e = Engine::open(root.path().into()).unwrap();
    let argv: Vec<String> = ["python", "-m", "unittest"].map(String::from).to_vec();
    e.begin_with(
        "fix",
        vec![],
        vec!["sign".into()],
        vec!["calc.py".into(), "test_calc.py".into()],
        "baseline",
        None,
        vec![argv.clone()],
        true,
    )
    .unwrap();
    fs::write(&test,"import unittest\nfrom calc import sign\nclass Check(unittest.TestCase):\n    def test_negative(self):\n        self.assertEqual(sign(-1), -1)\n").unwrap();
    fs::write(
        &file,
        "def sign(x):\n    if x<0:\n        return -1\n    return 0 if x==0 else 1\n",
    )
    .unwrap();
    let run = e.run_smart(argv.clone(), None, false, false, true).unwrap();
    assert_eq!(run["status"], "UNVERIFIED", "{run}");
    assert!(run["reason"]
        .as_str()
        .unwrap()
        .contains("boundary survived"));
    assert_eq!(run["changed_lines"]["hit"], 2);
    assert_eq!(run["changed_lines"]["eligible"], 3);
    assert_eq!(run["changed_lines"]["missed"][0], "calc.py:4");
    fs::write(&test,"import unittest\nfrom calc import sign\nclass Check(unittest.TestCase):\n    def test_sign(self):\n        self.assertEqual(sign(-1), -1)\n        self.assertEqual(sign(0), 0)\n        self.assertEqual(sign(1), 1)\n").unwrap();
    let complete = e.run_smart(argv, None, false, false, true).unwrap();
    assert_eq!(complete["status"], "PASS", "{complete}");
    assert_eq!(complete["reproductions"], 2);
    assert_eq!(complete["changed_lines"]["hit"], 3);
}

#[test]
fn green_full_scan_closes_pending_and_finish_checks_ledger_integrity() {
    let (root, e) = start(&[
        ("calc.py", "def twice(x): return x\n"),
        ("test_calc.py", "import unittest\n"),
    ]);
    fs::write(root.path().join("calc.py"), "def twice(x): return 2*x\n").unwrap();
    let bad = e.verify(None).unwrap();
    assert!(bad["review"]["open"].as_u64().unwrap() > 0);
    fs::write(root.path().join("test_calc.py"),"import unittest\nfrom calc import twice\nclass C(unittest.TestCase):\n    def test_value(self): self.assertEqual(twice(3),6)\n").unwrap();
    e.run_smart(
        ["python", "-m", "unittest"].map(String::from).to_vec(),
        None,
        false,
        false,
        true,
    )
    .unwrap();
    let green = e.verify(None).unwrap();
    assert_eq!(green["status"], "PASS", "{green}");
    assert!(green["review"]["resolved"].as_u64().unwrap() > 0);
    let file = root.path().join(".slopgate/findings.json");
    let raw = fs::read(&file).unwrap();
    let mut history: Value = serde_json::from_slice(&raw).unwrap();
    history["closed"] = json!(333);
    fs::write(&file, serde_json::to_vec(&history).unwrap()).unwrap();
    assert_eq!(e.finish().unwrap_err().code, "review");
    fs::write(&file, raw).unwrap();
    assert_eq!(e.finish().unwrap()["status"], "PASS");
}

#[test]
fn keyword_rename_and_removed_import_are_localized() {
    let (tmp, engine) = start(&[
        (
            "api.py",
            "def bill(value, fee=0): return value+fee\ndef stale(): return 2\n",
        ),
        (
            "client.py",
            "from api import bill as pay, stale\npay(1, fee=3)\n",
        ),
    ]);
    fs::write(
        tmp.path().join("api.py"),
        "def bill(value, tax=0): return value+tax\n",
    )
    .unwrap();
    let report = engine.verify(None).unwrap();
    let findings = report["findings"].as_array().unwrap();
    assert!(
        findings.iter().any(|f| f["path"] == "client.py"
            && f["line"] == 2
            && f["why"].as_str().unwrap().contains("fee")),
        "{report}"
    );
    fs::write(
        tmp.path().join("client.py"),
        "from api import bill as pay, stale\npay(1, tax=3)\n",
    )
    .unwrap();
    let report = engine.verify(None).unwrap();
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "client.py"
                && f["line"] == 1
                && f["why"].as_str().unwrap().contains("stale")),
        "{report}"
    );
}

#[test]
fn exported_javascript_aliases_and_defaults_are_distinct() {
    let (tmp, engine) = start(&[
        (
            "api.js",
            "function local(){} export {local as run}; export default function keep(){}\n",
        ),
        (
            "use.js",
            "import keep, { run as start } from './api.js'; start();\n",
        ),
    ]);
    fs::write(
        tmp.path().join("api.js"),
        "export default function keep(){}\n",
    )
    .unwrap();
    let report = engine.verify(None).unwrap();
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "use.js" && f["why"].as_str().unwrap().contains("exports run")),
        "{report}"
    );
    fs::write(
        tmp.path().join("api.js"),
        "export function run(){} export default function replacement(){}\n",
    )
    .unwrap();
    let report = engine.verify(None).unwrap();
    assert!(
        !report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["slug"] == "contract_change"),
        "{report}"
    );
}
