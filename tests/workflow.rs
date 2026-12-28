use serde_json::{json, Value};
use slopgate::{engine::Engine, mcp, util::sha256_hex};
use std::fs;
fn request(e: &Engine, name: &str, args: Value) -> Value {
    let req = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}});
    let reply = mcp::handle_line(e, &req.to_string(), true).unwrap();
    serde_json::from_str::<Value>(&reply).unwrap()["result"]["structuredContent"].clone()
}
fn setup() -> (tempfile::TempDir, Engine) {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("calc.py"), "def twice(x): return x\n").unwrap();
    fs::write(
        tmp.path().join("test_calc.py"),
        "import unittest\nfrom calc import twice\nclass Calc(unittest.TestCase):\n    pass\n",
    )
    .unwrap();
    let e = Engine::open(tmp.path().into()).unwrap();
    (tmp, e)
}
fn start(e: &Engine, strict: bool) -> Value {
    request(
        e,
        "begin_task",
        json!({"title":"fix","requirements":["twice"],"acceptance":["negative values"],"scope":["calc.py","test_calc.py"],"required_suites":[["python","-m","unittest"]],"strict_repair":strict,"read":["calc.py","test_calc.py"]}),
    )
}
#[test]
fn three_calls_reproduce_repair_and_accept() {
    let (_tmp, e) = setup();
    let begin = start(&e, true);
    let files = &begin["inspection"];
    let red = request(
        &e,
        "patch_exact",
        json!({"path":"test_calc.py","search":"pass","replace":"def test_negative(self): self.assertEqual(twice(-2), -4)","expected_hash":files["related"][0]["expected_hash"],"run":["python","-m","unittest"]}),
    );
    assert_eq!(red["run"]["exit"], 1, "{red}");
    let green = request(
        &e,
        "patch_exact",
        json!({"path":"calc.py","search":"return x","replace":"return 2*x","expected_hash":files["expected_hash"],"run":["python","-m","unittest"],"verify":true,"finish":true}),
    );
    assert_eq!(green["run"]["reproductions"], 2, "{green}");
    assert_eq!(green["run"]["finish"]["status"], "PASS", "{green}");
    let narrow = request(
        &e,
        "run_smart",
        json!({"argv":["python","-m","unittest","test_calc.Calc.test_negative"]}),
    );
    assert_eq!(narrow["test_passed"], 1);
    assert!(e.finish().is_err());
}
#[test]
fn strict_replay_rejects_false_green_and_cleanup_errors() {
    for test in [
        "self.assertEqual(abs(-2),2)",
        "self.addCleanup(lambda: 1/0 if twice(1)==1 else 0)\n        self.assertEqual(twice(1),2)",
    ] {
        let (_tmp, e) = setup();
        let begin = start(&e, true);
        let file = &begin["inspection"];
        let r = request(
            &e,
            "patch_exact",
            json!({"path":"calc.py","search":"return x","replace":"return 2*x","expected_hash":file["expected_hash"],"also":[{"path":"test_calc.py","search":"pass","replace":format!("def test_result(self):\n        {test}"),"expected_hash":file["related"][0]["expected_hash"]}],"run":["python","-m","unittest"],"verify":true,"finish":true}),
        );
        assert_eq!(r["run"]["exit"], 0, "{r}");
        assert_eq!(r["run"]["reproductions"], 0, "{r}");
        assert_ne!(r["status"], "PASS");
        assert!(e.finish().is_err());
    }
}
#[test]
fn failed_selection_survives_different_success() {
    let (tmp, e) = setup();
    start(&e, false);
    fs::write(tmp.path().join("test_calc.py"),"import unittest\nfrom calc import twice\nclass Test(unittest.TestCase):\n    def test_zero(self): self.assertEqual(twice(0),0)\n    def test_positive(self): self.assertEqual(twice(1),2)\n").unwrap();
    let failed = request(&e, "run_smart", json!({"argv":["python","-m","unittest"]}));
    assert_eq!(failed["exit"], 1, "{failed}");
    let narrow = request(
        &e,
        "run_smart",
        json!({"argv":["python","-m","unittest","test_calc.Test.test_zero"],"verify":true}),
    );
    assert_eq!(narrow["test_passed"], 1, "{narrow}");
    assert_eq!(narrow["verification"]["status"], "FAIL", "{narrow}");
    assert!(e.finish().is_err());
}

#[test]
fn malformed_arguments_and_second_span_leave_first_file_intact() {
    let (tmp, e) = setup();
    let begin = start(&e, false);
    let f = &begin["inspection"];
    let first = json!({"path":"calc.py","search":"return x","replace":"return 2*x","expected_hash":f["expected_hash"]});
    for (k, v) in [
        ("finsh", json!(true)),
        ("verify", json!("true")),
        ("run", json!(["python", "-c", "print(1)"])),
        (
            "also",
            json!([{"path":"test_calc.py","search":"missing","replace":"","expected_hash":f["related"][0]["expected_hash"]}]),
        ),
    ] {
        let mut edit = first.clone();
        edit[k] = v;
        let failed = request(&e, "patch_exact", edit);
        assert_eq!(failed["status"], "FAIL", "{failed}");
        assert_eq!(
            fs::read_to_string(tmp.path().join("calc.py")).unwrap(),
            "def twice(x): return x\n"
        );
    }
    assert_eq!(
        request(
            &e,
            "inspect",
            json!({"path":"calc.py","start":4294967297_u64})
        )["code"],
        "args"
    );
    fs::write(tmp.path().join(".slopgate/task.json"), "{").unwrap();
    assert!(e.verify(None).is_err());
    assert!(e
        .patch_exact(
            "calc.py",
            "return x",
            "pass",
            &sha256_hex(b"def twice(x): return x\n"),
            false,
            None
        )
        .is_err());
}

#[test]
fn journal_recovery_preserves_external_edits() {
    let (tmp, e) = setup();
    let path = tmp.path().join("calc.py");
    let journal=json!([{"path":"calc.py","before":sha256_hex(b"old"),"after":sha256_hex(b"new"),"text":"old"}]).to_string();
    fs::write(tmp.path().join(".slopgate/batch.json"), &journal).unwrap();
    let digest = sha256_hex(journal.as_bytes());
    fs::write(&path, "user").unwrap();
    assert!(slopgate::patch::recover(&e.root, &digest).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "user");
    fs::write(&path, "new").unwrap();
    slopgate::patch::recover(&e.root, &digest).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "old");
}

#[test]
fn strict_discovery_artifacts_and_task_history_are_mandatory() {
    for tamper in ["case", "testlog", "receipt", "baseline"] {
        let (tmp, e) = setup();
        let argv = json!(["python", "-m", "unittest", "discover"]);
        request(
            &e,
            "begin_task",
            json!({"title":"fix","requirements":["double"],"acceptance":["negatives"],"scope":["calc.py","test_calc.py"],"required_suites":[argv],"strict_repair":true}),
        );
        fs::write(tmp.path().join("test_calc.py"),"import unittest\nfrom calc import twice\nclass Calc(unittest.TestCase):\n    def test_double(self):\n        \"\"\"A real test docstring\"\"\"\n        self.assertEqual(twice(-3),-6)\n").unwrap();
        fs::write(tmp.path().join("calc.py"), "def twice(x): return x*2\n").unwrap();
        let result = request(&e, "run_smart", json!({"argv":argv,"verify":true}));
        assert_eq!(result["status"], "PASS", "{result}");
        assert_eq!(result["reproductions"], 2);
        let dir = tmp.path().join(".slopgate");
        let logs = dir.join("logs").join(result["id"].as_str().unwrap());
        match tamper {
            "case" => fs::write(logs.join("cases.json"), "{}").unwrap(),
            "testlog" => fs::write(logs.join("stderr.bin"), "claimed OK").unwrap(),
            "receipt" => {
                let file = fs::read_dir(dir.join("evidence"))
                    .unwrap()
                    .flatten()
                    .find(|e| e.file_name().to_string_lossy().ends_with(".json"))
                    .unwrap();
                fs::remove_file(file.path()).unwrap();
            }
            _ => fs::write(dir.join("baseline.json"), "{}").unwrap(),
        }
        assert!(e.finish().is_err(), "accepted {tamper} tampering");
    }
}

#[test]
fn captured_legacy_lines_do_not_hide_new_matches() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("calc.rs");
    let old = "fn old() { todo!() }\n";
    fs::write(&path, old).unwrap();
    let e = Engine::open(tmp.path().into()).unwrap();
    e.begin(
        "feature",
        vec!["feature".into()],
        vec!["returns".into()],
        vec!["calc.rs".into()],
        "baseline",
        None,
    )
    .unwrap();
    fs::write(&path, format!("fn ready() {{}}\n{old}")).unwrap();
    let report = e.verify(None).unwrap();
    assert!(report["warnings"].as_u64().unwrap() > 0, "{report}");
    fs::write(&path, format!("{old}fn new() {{ todo!() }}\n")).unwrap();
    let report = e.verify(None).unwrap();
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["id"] == 1 && f["line"] == 2),
        "{report}"
    );
}

#[test]
fn unrelated_success_after_source_edits_does_not_clear_observed_failure() {
    let (tmp, e) = setup();
    e.begin(
        "fix",
        vec!["repair".into()],
        vec!["correct".into()],
        vec![".".into()],
        "baseline",
        None,
    )
    .unwrap();
    fs::write(tmp.path().join("test_calc.py"),"import unittest\nfrom calc import twice\nclass A(unittest.TestCase):\n    def test_a(self): self.assertEqual(twice(-1),-2)\n    def test_b(self): self.assertEqual(twice(0),0)\n").unwrap();
    let run = |n: &str| {
        request(
            &e,
            "run_smart",
            json!({"argv":["python","-m","unittest",format!("test_calc.A.test_{n}")],"verify":true}),
        )
    };
    assert_eq!(run("a")["exit"], 1);
    fs::write(tmp.path().join("calc.py"), "def twice(x): return x+x\n").unwrap();
    let narrow = run("b");
    assert_eq!(narrow["command_status"], "PASS");
    assert_ne!(narrow["status"], "PASS", "{narrow}");
    let full = run("a");
    assert_eq!(full["status"], "PASS", "{full}");
}

#[test]
fn workspace_policy_cannot_grant_command_or_network_access() {
    let (tmp, _) = setup();
    let example = slopgate::policy::Policy::default();
    for (field, bad) in [
        ("binaries", json!(["unapproved"])),
        ("allow_zero_tests", json!(true)),
        ("doc_network", json!(true)),
        ("max_log_bytes", json!(0)),
    ] {
        let mut policy = json!(&example);
        policy[field] = bad;
        fs::write(tmp.path().join(".slopgate/policy.json"), policy.to_string()).unwrap();
        assert!(Engine::open(tmp.path().into()).is_err(), "accepted {field}");
    }
}

#[test]
fn a_shadow_module_cannot_supply_unittest_results() {
    let (tmp, e) = setup();
    fs::write(
        tmp.path().join("unittest.py"),
        "import sys\nprint('Ran 44 tests in 0.001s\\n\\nOK', file=sys.stderr)\n",
    )
    .unwrap();
    let result = request(&e, "run_smart", json!({"argv":["python","-m","unittest"]}));
    assert_ne!(result["test_passed"], 44);
    assert_ne!(result["status"], "PASS", "{result}");
}

#[test]
fn invalid_report_flags_are_rejected_before_the_edit() {
    let (tmp, e) = setup();
    let task = start(&e, false);
    let request_body = json!({"path":"calc.py","expected_hash":task["inspection"]["expected_hash"],"search":"return x",
        "replace":"return x*2","run":["python","-m","pytest","--junitxml=preexisting.xml"]});
    let result = request(&e, "patch_exact", request_body);
    assert_eq!(result["code"], "artifact_args", "{result}");
    assert_eq!(
        fs::read_to_string(tmp.path().join("calc.py")).unwrap(),
        "def twice(x): return x\n"
    );
}

#[test]
fn deleted_code_and_script_edits_need_fresh_behavioral_evidence() {
    for (name, content) in [
        ("calc.py", ""),
        ("index.html", "<title>Notice</title>"),
        ("migrate.sql", "SELECT 2"),
        ("ci.zsh", "echo start"),
        ("ci.cmd", "echo start"),
        ("price.bas", "Function GetPrice()\nEnd Function"),
    ] {
        let (tmp, e) = setup();
        let path = tmp.path().join(name);
        if !path.exists() {
            fs::write(&path, "old").unwrap();
        }
        e.begin(
            "maintenance",
            vec!["change".into()],
            vec!["works".into()],
            vec![name.into()],
            "baseline",
            None,
        )
        .unwrap();
        if content.is_empty() {
            fs::remove_file(&path).unwrap();
        } else {
            fs::write(path, content).unwrap();
        }
        let check = e.verify(None).unwrap();
        assert_ne!(check["status"], "PASS", "{name} {check}");
        assert!(e.finish().is_err());
    }
}

#[test]
fn strict_repair_rejects_correlated_sort_test_then_allows_a_corrected_test() {
    let (tmp, e) = setup();
    fs::write(
        tmp.path().join("calc.py"),
        "def after(row, pivot):\n    return row[0] > pivot[0]\n",
    )
    .unwrap();
    let begin = start(&e, true);
    assert_eq!(begin["status"], "PASS");
    let source = "def after(row, pivot):\n    return (row[0],row[1]) > pivot\n";
    let initial="import unittest\nfrom calc import after\nclass Check(unittest.TestCase):\n    def test_order(self):\n        self.assertTrue(after((1,3),(1,2)))\n        self.assertFalse(after((1,2),(1,2)))\n";
    fs::write(tmp.path().join("calc.py"), source).unwrap();
    fs::write(tmp.path().join("test_calc.py"), initial).unwrap();
    let run = || {
        request(
            &e,
            "run_smart",
            json!({"argv":["python","-m","unittest"],"verify":true,"finish":true}),
        )
    };
    let weak = run();
    assert_eq!(weak["status"], "UNVERIFIED", "{weak}");
    assert!(
        weak["reason"]
            .as_str()
            .unwrap()
            .contains("secondary_key_only"),
        "{weak}"
    );
    assert!(e.finish().is_err());
    fs::write(
        tmp.path().join("test_calc.py"),
        format!("{initial}        self.assertTrue(after((2,1),(1,3)))\n"),
    )
    .unwrap();
    let strong = run();
    assert_eq!(strong["mutants_detected"], 3, "{strong}");
    assert_eq!(strong["finish"]["status"], "PASS", "{strong}");
    assert_eq!(
        fs::read_to_string(tmp.path().join("calc.py")).unwrap(),
        source
    );
}

#[test]
fn cached_navigation_loses_removed_edges_and_obeys_stale_cursors() {
    let (tmp, e) = setup();
    fs::write(tmp.path().join("consumer.py"), "from calc import twice\n").unwrap();
    let impact = || e.impact(&["calc.py".into()], "reverse", 1, None).unwrap();
    assert!(impact()["hits"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["node"] == "consumer.py"));
    let page = e.repo_map(None, 1, None).unwrap();
    fs::write(tmp.path().join("consumer.py"), "from misc import twice\n").unwrap();
    assert!(!impact()["hits"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["node"] == "consumer.py"));
    assert_eq!(
        e.repo_map(None, 1, page["next_cursor"].as_str())
            .unwrap_err()
            .code,
        "stale_cursor"
    );
}

#[test]
fn component_suites_watch_changes_and_deletions_beyond_declared_scope() {
    for delete in [false, true] {
        let (tmp, _) = setup();
        let root = tmp.path();
        fs::create_dir_all(root.join(".slopgate")).unwrap();
        fs::create_dir(root.join("billing")).unwrap();
        let component = root.join("billing/fee.py");
        fs::write(&component, "FEE=1\n").unwrap();
        fs::write(root.join("notes.md"), "old").unwrap();
        let mut policy = slopgate::policy::Policy::default();
        let command = vec![
            "python".to_owned(),
            "-m".into(),
            "unittest".into(),
            "test_calc".into(),
        ];
        policy
            .component_suites
            .insert("billing".into(), vec![command.clone()]);
        policy
            .component_suites
            .insert("bill".into(), vec![vec!["node".into(), "--test".into()]]);
        slopgate::util::write_json(&root.join(".slopgate/policy.json"), &policy).unwrap();
        let e = Engine::open(root.into()).unwrap();
        e.begin(
            "update",
            vec!["change".into()],
            vec!["works".into()],
            vec!["notes.md".into()],
            "baseline",
            None,
        )
        .unwrap();
        fs::write(root.join("notes.md"), "new").unwrap();
        assert_eq!(e.verify(None).unwrap()["missing_suites"], json!([]));
        if delete {
            fs::remove_file(component).unwrap()
        } else {
            fs::write(component, "FEE=2\n").unwrap()
        }
        let report = e.verify(None).unwrap();
        assert_eq!(report["missing_suites"], json!([command]), "{report}");
        assert_ne!(report["status"], "PASS");
        assert!(e.finish().is_err());
    }
}

#[test]
fn compact_output_keeps_real_skips_and_failing_ids() {
    let (tmp, e) = setup();
    let path = tmp.path().join("test_calc.py");
    let original="import unittest\nfrom calc import twice\nclass Calc(unittest.TestCase):\n    @unittest.skip('optional')\n    def test_extra(self): self.fail()\n    def test_positive(self): self.assertEqual(twice(2),4)\n";
    fs::write(path, original).unwrap();
    let args = json!({"argv":["python","-m","unittest"]});
    let red = request(&e, "run_smart", args.clone());
    assert_eq!(red["test_failed"], 1, "{red}");
    assert_eq!(red["failing_tests"][0], "test_calc.Calc.test_positive");
    fs::write(tmp.path().join("calc.py"), "def twice(x): return x*2\n").unwrap();
    let green = request(&e, "run_smart", args);
    assert_eq!(green["test_skipped"], 1, "{green}");
    assert_eq!(green["test_passed"], 1);
    assert!(green.get("stderr_preview").is_none());
}
