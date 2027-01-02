use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use slopgate::exec::{self, RunSpec};
use slopgate::policy::Policy;

fn temp(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("sg-gate-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn rpc(stdin: &mut impl Write, reader: &mut impl BufRead, payload: &str) -> serde_json::Value {
    writeln!(stdin, "{payload}").unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    serde_json::from_str(line.trim()).unwrap()
}

#[test]
fn mcp_stdio_covers_legacy_modern_and_malformed_json() {
    let root = temp("mcp");
    let mut child = Command::new(env!("CARGO_BIN_EXE_slopgate"))
        .args(["--root", &root.display().to_string(), "serve"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    let bad = rpc(&mut stdin, &mut reader, "{");
    assert_eq!(bad["error"]["code"], -32700);

    let init = rpc(
        &mut stdin,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{}}}"#,
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
    )
    .unwrap();

    let tools = rpc(
        &mut stdin,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
    );
    let names = tools["result"]["tools"].as_array().unwrap();
    assert!(names.iter().any(|tool| tool["name"] == "begin_task"));
    assert_eq!(tools["result"]["ttlMs"], 0);
    assert_eq!(tools["result"]["cacheScope"], "private");

    let modern = rpc(
        &mut stdin,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":3,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#,
    );
    assert_eq!(modern["result"]["resultType"], "complete");
    assert_eq!(modern["result"]["supportedVersions"][0], "2026-07-28");
    assert_eq!(modern["result"]["cacheScope"], "private");
    assert_eq!(modern["result"]["ttlMs"], 0);
    let mut params = serde_json::json!({
        "_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}
    });
    let mut pages = 0;
    loop {
        let request = serde_json::json!({
            "jsonrpc":"2.0","id":10 + pages,"method":"tools/list","params":params
        });
        let reply = rpc(&mut stdin, &mut reader, &request.to_string());
        let page = &reply["result"];
        assert!(page["tools"].is_array());
        assert_eq!(page["resultType"], "complete");
        assert_eq!(page["ttlMs"], 0);
        assert_eq!(page["cacheScope"], "private");
        pages += 1;
        let Some(cursor) = page.get("nextCursor") else {
            break;
        };
        assert!(pages < 10, "tool catalog did not terminate");
        params["cursor"] = cursor.clone();
    }
    for (method, key) in [
        ("resources/list", "resources"),
        ("resources/templates/list", "resourceTemplates"),
    ] {
        let request = serde_json::json!({
            "jsonrpc":"2.0","id":5,"method":method,
            "params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}
        });
        let reply = rpc(&mut stdin, &mut reader, &request.to_string());
        let rows = reply["result"][key].as_array().unwrap();
        if key == "resources" {
            let ids: Vec<_> = rows.iter().map(|r| r["uri"].as_str().unwrap()).collect();
            assert_eq!(
                ids,
                [
                    "slopgate://task/current",
                    "slopgate://findings/open",
                    "slopgate://policy/summary",
                    "slopgate://repo/map"
                ]
            );
        } else {
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["uriTemplate"], "slopgate://logs/{id}");
        }
        assert_eq!(reply["result"]["ttlMs"], 0);
        assert_eq!(reply["result"]["cacheScope"], "private");
    }

    let rejected = rpc(
        &mut stdin,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"1999-01-01"}}}"#,
    );
    assert_eq!(rejected["error"]["code"], -32022);

    drop(stdin);
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn process_tree_timeout_kills_the_grandchild() {
    let root = temp("tree");
    let bin = env!("CARGO_BIN_EXE_slopgate");
    // Separate cold debug-executable startup from the measured process-tree timeout.
    let warm = Command::new(bin)
        .args(["__worker", "echo", "ready"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(warm.status.success());
    assert_eq!(String::from_utf8(warm.stdout).unwrap().trim(), "ready");
    let pid_file = root.join("child.pid");
    let marker = pid_file.clone();
    // Preflight hashes the debug executable before the command timeout starts.
    // Keep observing through preflight and execution, even on a slow runner.
    let (stop, finished) = std::sync::mpsc::channel::<()>();
    let observed = thread::spawn(move || {
        while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
            finished.recv_timeout(Duration::from_millis(20))
        {
            if let Some(pid) = std::fs::read_to_string(&marker)
                .ok()
                .and_then(|s| s.trim().parse::<u32>().ok())
            {
                if process_alive(pid) {
                    return Some(pid);
                }
            }
        }
        None
    });
    let policy = Policy {
        extra_binary_paths: vec![bin.to_string()],
        ..Policy::default()
    };
    let receipt = exec::run(
        &root,
        &policy,
        &RunSpec {
            argv: vec![
                bin.to_string(),
                "__worker".into(),
                "tree".into(),
                pid_file.display().to_string(),
            ],
            cwd: root.clone(),
            timeout: Duration::from_secs(8),
            network: false,
            extra_env: vec![],
            max_output: 64 * 1024,
            shell: false,
            hermetic: true,
            cancel: None,
        },
    )
    .unwrap();
    drop(stop);
    assert!(
        receipt.timed_out,
        "status {} isolation {}",
        receipt.status, receipt.isolation
    );
    assert_eq!(receipt.status, "UNVERIFIED");
    #[cfg(windows)]
    assert_eq!(receipt.isolation, "job_object");
    #[cfg(unix)]
    assert_eq!(receipt.isolation, "process_group");
    thread::sleep(Duration::from_millis(300));
    let pid_text = std::fs::read_to_string(&pid_file).unwrap_or_else(|_| {
        std::fs::read_to_string(format!("{}.err", pid_file.display()))
            .unwrap_or_else(|_| format!("missing pid; stderr={}", receipt.stderr_preview))
    });
    let pid: u32 = pid_text
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("grandchild record: {pid_text}"));
    assert_eq!(
        observed.join().unwrap(),
        Some(pid),
        "grandchild was never observed alive"
    );
    assert!(!process_alive(pid), "grandchild {pid} survived the timeout");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn log_quota_marks_the_run_unverified() {
    let root = temp("flood");
    let bin = env!("CARGO_BIN_EXE_slopgate");
    let policy = Policy {
        extra_binary_paths: vec![bin.to_string()],
        ..Policy::default()
    };
    let receipt = exec::run(
        &root,
        &policy,
        &RunSpec {
            argv: vec![
                bin.to_string(),
                "__worker".into(),
                "flood".into(),
                "1024".into(),
            ],
            cwd: root.clone(),
            timeout: Duration::from_secs(20),
            network: false,
            extra_env: vec![],
            max_output: 64,
            shell: false,
            hermetic: true,
            cancel: None,
        },
    )
    .unwrap();
    assert!(
        receipt.truncated && !receipt.timed_out,
        "exit {:?} status {} timed_out {} duration {} stdout {:?} stderr {:?}",
        receipt.exit,
        receipt.status,
        receipt.timed_out,
        receipt.duration_ms,
        receipt.stdout_preview,
        receipt.stderr_preview
    );
    assert_eq!(receipt.status, "UNVERIFIED");
    let logged = std::fs::read(
        root.join(".slopgate")
            .join("logs")
            .join(&receipt.id)
            .join("stderr.bin"),
    )
    .unwrap_or_default();
    let logged = String::from_utf8_lossy(&logged);
    assert!(logged.contains("SLOPGATE_LOG_TRUNCATED"), "{logged}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn patch_rejects_parent_escape() {
    let root = temp("patch");
    std::fs::write(root.join("keep.txt"), "alpha\n").unwrap();
    let err =
        slopgate::patch::patch_exact(&root, "../outside.txt", "alpha", "beta", "00").unwrap_err();
    assert_eq!(err.code, "path_escape");
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut code);
        let _ = CloseHandle(handle);
        ok != 0 && code == STILL_ACTIVE as u32
    }
}

#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

#[cfg(not(any(windows, unix)))]
fn process_alive(_pid: u32) -> bool {
    true
}

fn call(
    engine: &slopgate::engine::Engine,
    name: &str,
    args: serde_json::Value,
) -> serde_json::Value {
    let request = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}});
    let reply = slopgate::mcp::handle_line(engine, &request.to_string(), true).unwrap();
    let value: serde_json::Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(value["result"]["isError"], false, "{value}");
    value["result"]["structuredContent"].clone()
}

#[test]
fn real_unittest_run_rejects_wrong_answer_zero_tests_and_stale_pass() {
    use serde_json::json;
    use std::fs;
    let root = temp("real-unittest");
    let engine = slopgate::engine::Engine::open(root.clone()).unwrap();
    fs::write(root.join("calc.py"), "def twice(x): return x\n").unwrap();
    fs::create_dir(root.join("tests")).unwrap();
    let begin = || {
        engine
            .begin(
                "double",
                vec!["double inputs".into()],
                vec!["unit tests pass".into()],
                vec!["calc.py".into(), "tests/".into()],
                "baseline",
                None,
            )
            .unwrap()
    };
    begin();
    fs::write(root.join("tests/test_calc.py"),"import unittest\nfrom calc import twice\nclass Calc(unittest.TestCase):\n    def test_double(self):\n        self.assertEqual(twice(-3), -6)\n").unwrap();
    let run = |pattern: &str| {
        call(
            &engine,
            "run_smart",
            json!({"argv":["python","-m","unittest","discover","-s","tests","-p",pattern],"verify":true}),
        )
    };
    let failed = run("test*.py");
    assert_eq!(failed["status"], "FAIL", "{failed}");
    assert_eq!(failed["verification"]["status"], "FAIL");
    assert!(failed["stderr_preview"]
        .as_str()
        .unwrap()
        .contains("AssertionError"));
    let read = call(&engine, "inspect", json!({"path":"calc.py"}));
    assert!(read.get("symbols").is_none());
    call(
        &engine,
        "patch_exact",
        json!({"path":"calc.py","search":"return x","replace":"return 2*x","expected_hash":read["expected_hash"]}),
    );
    let spoof = call(
        &engine,
        "run_smart",
        json!({"argv":["python","-c","print('1 passed in 0.01s')"]}),
    );
    assert!(spoof["test_passed"].is_null());
    assert_eq!(engine.verify(None).unwrap()["status"], "UNVERIFIED");
    let zero = run("missing*.py");
    assert_ne!(zero["verification"]["status"], "PASS", "{zero}");
    assert!(engine.finish().is_err());
    let passed = run("test*.py");
    assert_eq!(passed["test_passed"], 1, "{passed}");
    assert_eq!(passed["verification"]["status"], "PASS", "{passed}");
    assert!(passed.get("stderr_preview").is_none());
    assert_eq!(engine.finish().unwrap()["status"], "PASS");
    fs::write(root.join("calc.py"), "def twice(x): return 99\n").unwrap();
    assert_eq!(engine.finish().unwrap_err().code, "no_evidence");
    fs::write(root.join("calc.py"), "def twice(x): return 2*x\n").unwrap();
    begin();
    assert_eq!(engine.finish().unwrap_err().code, "no_evidence");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn baseline_rejects_weaker_skipped_and_tautological_tests() {
    use std::fs;
    let root = temp("weak-tests");
    let engine = slopgate::engine::Engine::open(root.clone()).unwrap();
    let file = root.join("test_calc.py");
    fs::write(
        &file,
        "def test_calc():\n    assert calc(2) == 4\n    assert calc(-2) == -4\n",
    )
    .unwrap();
    engine
        .begin(
            "double",
            vec!["double inputs".into()],
            vec!["negative input".into()],
            vec!["test_calc.py".into()],
            "baseline",
            None,
        )
        .unwrap();
    for (body,slug) in [
        ("def test_calc():\n    assert calc(2) == 4\n","weakened_assertions"),
        ("@pytest.mark.skip\ndef test_calc():\n    assert calc(2) == 4\n    assert calc(-2) == -4\n","disabled_tests"),
        ("def test_calc():\n    assert True\n","always_pass"),
        ("def test_calc():\n    assert value == value\n","tautologies"),
    ] {
        fs::write(&file,body).unwrap();
        let report=engine.verify(None).unwrap();
        assert_eq!(report["status"],"FAIL","{report}");
        assert!(report["findings"].as_array().unwrap().iter().any(|hit|hit["slug"]==slug),"{report}");
    }
    fs::remove_file(file).unwrap();
    let report = engine.verify(None).unwrap();
    assert!(
        report["findings"].to_string().contains("deleted_tests"),
        "{report}"
    );
    assert_eq!(report["status"], "FAIL");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn map_pages_advance_and_inspection_is_range_aware() {
    use std::fs;
    let root = temp("pages");
    let engine = slopgate::engine::Engine::open(root.clone()).unwrap();
    for i in 0..90 {
        fs::write(
            root.join(format!("module_{i:03}.py")),
            "a = 1\nb = 2\nc = 3\n",
        )
        .unwrap();
    }
    let mut cursor = None;
    let mut paths = std::collections::BTreeSet::new();
    loop {
        let page = engine.repo_map(None, 2000, cursor.as_deref()).unwrap();
        assert!(page.to_string().len() < 4200);
        for row in page["lines"].as_array().unwrap() {
            assert!(paths.insert(row["path"].as_str().unwrap().to_string()));
        }
        cursor = page["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(paths.len(), 90);
    for i in 1..=3 {
        let page = engine
            .inspect("module_000.py", Some(i), Some(i), None)
            .unwrap();
        assert!(page["text"].as_str().unwrap().ends_with(&i.to_string()));
    }
    assert_eq!(
        engine
            .impact(&[], "both", 1, Some("v1:18446744073709551615"))
            .unwrap()["hits"],
        serde_json::json!([])
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn tracked_baseline_and_partial_check_cannot_authorize_completion() {
    use std::fs;
    let root = temp("tracked");
    let doc = root.join("README.md");
    fs::write(&doc, "original\n").unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "README.md"]);
    git(&[
        "-c",
        "user.name=Gate Test",
        "-c",
        "user.email=test@example.org",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "baseline",
    ]);
    let engine = slopgate::engine::Engine::open(root.clone()).unwrap();
    engine
        .begin(
            "docs",
            vec!["document setup".into()],
            vec!["instructions present".into()],
            vec!["README.md".into()],
            "baseline",
            None,
        )
        .unwrap();
    let unchanged = engine.verify(None).unwrap();
    assert_eq!(unchanged["status"], "UNVERIFIED", "{unchanged}");
    fs::write(&doc, "setup instructions\n").unwrap();
    let partial = engine.verify(Some("README.md")).unwrap();
    assert_eq!(partial["status"], "PASS", "{partial}");
    assert!(engine.finish().is_err());
    assert_eq!(engine.verify(None).unwrap()["status"], "PASS");
    assert_eq!(engine.finish().unwrap()["status"], "PASS");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn printed_assertions_and_comments_are_not_checks() {
    assert_eq!(
        slopgate::rules::assertion_count("print('assert x == 3')\n# assert x\n// assert!(ok)\n"),
        0
    );
    assert_eq!(
        slopgate::rules::assertion_count(
            "    self.assertEqual(calc(2), 4)\n    assert calc(-2) == -4"
        ),
        2
    );
}

#[test]
fn related_reads_preserve_per_file_guards_and_isolate_path_errors() {
    use serde_json::json;
    use std::fs;
    let root = temp("also");
    let engine = slopgate::engine::Engine::open(root.clone()).unwrap();
    fs::write(root.join("one.py"), "a = 1\n").unwrap();
    fs::write(root.join("two.py"), "b = 2\n").unwrap();
    let read = call(
        &engine,
        "inspect",
        json!({"path":"one.py","also":["two.py","../outside.py"]}),
    );
    assert_eq!(read["text"], "a = 1");
    let second = &read["related"][0];
    assert_eq!(second["text"], "b = 2");
    assert_ne!(second["expected_hash"], read["expected_hash"]);
    assert!(read["related"][1]["code"].is_string());
    assert!(read["related"][1].get("text").is_none());
    let edit = json!({"path":"two.py","search":"b = 2","expected_hash":second["expected_hash"]});
    let request = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"patch_exact","arguments":edit}});
    let reply = slopgate::mcp::handle_line(&engine, &request.to_string(), true).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&reply).unwrap()["result"]["isError"],
        true
    );
    assert_eq!(fs::read_to_string(root.join("two.py")).unwrap(), "b = 2\n");
    call(
        &engine,
        "patch_exact",
        json!({"path":"two.py","search":"b = 2","replace":"b = 5","expected_hash":second["expected_hash"]}),
    );
    assert_eq!(fs::read_to_string(root.join("two.py")).unwrap(), "b = 5\n");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn broad_conflict_handling_requires_an_independent_constraint_on_the_same_table() {
    use std::fs;
    let root = temp("conflict");
    let path = root.join("store.py");
    let ddl="db.execute('CREATE TABLE IF NOT EXISTS events (key TEXT UNIQUE, size INTEGER CHECK(size > 0))')\n";
    fs::write(&path, ddl).unwrap();
    let engine = slopgate::engine::Engine::open(root.clone()).unwrap();
    engine
        .begin(
            "deduplicate",
            vec!["only suppress duplicates".into()],
            vec!["preserve errors".into()],
            vec!["store.py".into()],
            "baseline",
            None,
        )
        .unwrap();
    for (body,blocked) in [
        ("db.execute('insert or ignore into events values (?, ?)', args)",true),
        ("try:\n    db.execute('INSERT INTO events VALUES (?, ?)', args)\nexcept sqlite3.IntegrityError:\n    pass",true),
        ("db.execute('INSERT INTO events VALUES (?, ?) ON CONFLICT(key) DO NOTHING', args)",false),
        ("db.execute('INSERT OR IGNORE INTO metrics VALUES (?, ?)', args)",false),
        ("try:\n    db.execute('INSERT INTO events VALUES (?, ?)', args)\nexcept sqlite3.IntegrityError as e:\n    if 'UNIQUE constraint failed' in str(e):\n        return False\n    raise",true),
        ("db.execute('INSERT INTO events VALUES (?, ?) ON CONFLICT DO NOTHING', args)",true),
        ("db.execute('INSERT INTO events VALUES (?, ?) ON CONFLICT(key) DO NOTHING', args)",false),
        ("# INSERT OR IGNORE INTO events would hide errors",false),
    ] {
        fs::write(&path,format!("{ddl}{body}\n")).unwrap();
        let report=engine.verify(None).unwrap();
        assert_eq!(report["findings"].to_string().contains("broad_sqlite_conflict"),blocked,"{report}");
        if blocked {assert_eq!(report["status"],"FAIL");}
    }
    fs::remove_dir_all(root).unwrap();
}
