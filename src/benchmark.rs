use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

thread_local! {
    static LAST_FEEDBACK: RefCell<String> = const { RefCell::new(String::new()) };
}

use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::Result;
use crate::util::estimate_tokens;

#[derive(Debug, Clone, Deserialize)]
pub struct Task {
    pub id: String,
    pub tier: String,
    pub category: u16,
    pub language: String,
    pub requirement: String,
    pub starter: String,
    pub reference: String,
    pub check: String,
    /// Which suite this task belongs to. Empty on older catalog rows.
    #[serde(default)]
    pub bench: String,
}

pub fn tasks() -> Vec<Task> {
    serde_json::from_str(include_str!("../fixtures/benchmark/tasks.json")).unwrap_or_default()
}

pub fn subsets() -> Vec<Task> {
    serde_json::from_str(include_str!("../fixtures/benchmark/subsets.json")).unwrap_or_default()
}

pub fn expansion() -> Vec<Task> {
    serde_json::from_str(include_str!("../fixtures/benchmark/expansion.json")).unwrap_or_default()
}

/// Core catalog, language subset, and the expansion pack. This is the standard compare.
pub fn suite() -> Vec<Task> {
    let mut all = Vec::new();
    for (rows, default_bench) in [
        (tasks(), "core"),
        (subsets(), "language-subset"),
        (expansion(), "expansion"),
    ] {
        for mut task in rows {
            if task.bench.is_empty() {
                task.bench = default_bench.to_string();
            }
            all.push(task);
        }
    }
    all
}

pub fn run(root: &Path, graders: bool, tier: Option<&str>) -> Result<Value> {
    let all = tasks();
    let selected: Vec<&Task> = all
        .iter()
        .filter(|task| tier.map(|want| task.tier == want).unwrap_or(true))
        .collect();
    if !graders {
        return Ok(json!({
            "status": "UNVERIFIED",
            "tasks": selected.len(),
            "reason": "Catalog is loaded. Pass --graders to execute local oracles. Paid model runs are not started.",
        }));
    }
    let mut results = Vec::new();
    let mut failed = 0u32;
    let mut unverified = 0u32;
    let mut turns = 0u64;
    let mut tokens_in = 0u64;
    let mut tokens_out = 0u64;
    let started = std::time::Instant::now();
    for task in selected {
        let task_started = std::time::Instant::now();
        let outcome = grade_pair(task);
        let inbound = format!("{}\n{}", task.starter, task.reference);
        let task_in = estimate_tokens(&inbound).tokens as u64;
        let task_out = estimate_tokens(outcome).tokens as u64;
        turns += 2;
        tokens_in += task_in;
        tokens_out += task_out;
        if outcome != "PASS" && outcome != "UNVERIFIED" {
            failed += 1;
        }
        if outcome == "UNVERIFIED" {
            unverified += 1;
        }
        results.push(json!({
            "id": task.id,
            "tier": task.tier,
            "language": task.language,
            "status": outcome,
            "duration_ms": task_started.elapsed().as_millis() as u64,
            "turns": 2,
            "tokens_in": task_in,
            "tokens_out": task_out,
            "token_method": TOKEN_METHOD,
        }));
    }
    let _ = root;
    let status = if failed > 0 {
        "FAIL"
    } else if unverified > 0 {
        "UNVERIFIED"
    } else {
        "PASS"
    };
    Ok(json!({
        "status": status,
        "failed": failed,
        "unverified": unverified,
        "duration_ms": started.elapsed().as_millis() as u64,
        "turns": turns,
        "tokens_in": tokens_in,
        "tokens_out": tokens_out,
        "token_method": TOKEN_METHOD,
        "model_tokens": Value::Null,
        "results": results,
        "note": "Local oracle results only. Each task is two grader turns, starter then reference. Token counts are chars/4 payload estimates. Model host telemetry stays UNVERIFIED.",
    }))
}

pub fn compare(tier: Option<&str>) -> Result<Value> {
    let selected: Vec<Task> = suite()
        .into_iter()
        .filter(|task| tier.map(|want| task.tier == want).unwrap_or(true))
        .collect();
    let mut results = Vec::new();
    let mut failed = 0u32;
    let mut unverified = 0u32;
    let mut passed = 0u32;
    let started = std::time::Instant::now();
    for task in &selected {
        let row = compare_task(task);
        match row["status"].as_str() {
            Some("PASS") => passed += 1,
            Some("UNVERIFIED") => unverified += 1,
            _ => failed += 1,
        }
        results.push(row);
    }
    let status = if failed > 0 {
        "FAIL"
    } else if unverified > 0 {
        "UNVERIFIED"
    } else {
        "PASS"
    };
    let mut tiers = serde_json::Map::new();
    for tier_name in ["easy", "medium", "hard", "difficult", "extreme", "brutal"] {
        let rows: Vec<&Value> = results
            .iter()
            .filter(|row| row["tier"].as_str() == Some(tier_name))
            .collect();
        if rows.is_empty() {
            continue;
        }
        let mut duration_ms = 0u64;
        let mut turns = 0u64;
        let mut tokens_in = 0u64;
        let mut tokens_out = 0u64;
        for row in &rows {
            duration_ms += row["usage"]["without_mcp"]["duration_ms"]
                .as_u64()
                .unwrap_or(0);
            duration_ms += row["usage"]["with_mcp"]["duration_ms"]
                .as_u64()
                .unwrap_or(0);
            turns += row["usage"]["without_mcp"]["turns"].as_u64().unwrap_or(0);
            turns += row["usage"]["with_mcp"]["turns"].as_u64().unwrap_or(0);
            tokens_in += row["usage"]["without_mcp"]["tokens_in"]
                .as_u64()
                .unwrap_or(0);
            tokens_in += row["usage"]["with_mcp"]["tokens_in"].as_u64().unwrap_or(0);
            tokens_out += row["usage"]["without_mcp"]["tokens_out"]
                .as_u64()
                .unwrap_or(0);
            tokens_out += row["usage"]["with_mcp"]["tokens_out"].as_u64().unwrap_or(0);
        }
        tiers.insert(
            tier_name.into(),
            json!({
                "tasks": rows.len(),
                "pass": rows.iter().filter(|row| row["with_mcp"] == "PASS").count(),
                "fail": rows.iter().filter(|row| row["with_mcp"] == "FAIL").count(),
                "without_pass": rows.iter().filter(|row| row["without_mcp"] == "PASS").count(),
                "with_pass": rows.iter().filter(|row| row["with_mcp"] == "PASS").count(),
                "unverified": rows.iter().filter(|row| row["status"] == "UNVERIFIED").count(),
                "arm_duration_ms": duration_ms,
                "turns": turns,
                "tokens_in": tokens_in,
                "tokens_out": tokens_out,
            }),
        );
    }
    let totals = sum_usage(&results);
    let duration_ms = started.elapsed().as_millis() as u64;
    Ok(json!({
        "status": status,
        "tasks": selected.len(),
        "passed": passed,
        "failed": failed,
        "unverified": unverified,
        "solver": "diagnose-or-blind",
        "same_solver": false,
        "comparison": "Reference-assisted harness control. No live model or measured token savings.",
        "without_passed": results.iter().filter(|row| row["without_mcp"] == "PASS").count(),
        "with_passed": results.iter().filter(|row| row["with_mcp"] == "PASS").count(),
        "model": Value::Null,
        "llm": "UNVERIFIED",
        "arms": ["without_mcp", "with_mcp"],
        "duration_ms": duration_ms,
        "elapsed_ms": duration_ms,
        "turns": totals.turns,
        "tokens_in": totals.tokens_in,
        "tokens_out": totals.tokens_out,
        "token_method": TOKEN_METHOD,
        "model_tokens": Value::Null,
        "arm_duration_ms": {
            "without_mcp": totals.without_ms,
            "with_mcp": totals.with_ms,
        },
        "arm_turns": {
            "without_mcp": totals.without_turns,
            "with_mcp": totals.with_turns,
        },
        "arm_tokens_in": {
            "without_mcp": totals.without_in,
            "with_mcp": totals.with_in,
        },
        "arm_tokens_out": {
            "without_mcp": totals.without_out,
            "with_mcp": totals.with_out,
        },
        "per_tier": tiers,
        "per_bench": bench_summary(&results),
        "yard": crate::engine::planted_repo().unwrap_or_else(|err| {
            json!({"status": "FAIL", "message": err.message})
        }),
        "results": results,
        "note": "Standard compare runs both arms on the core catalog and the language subset, then measures the planted 1000-file repo. The solver is diagnose-or-blind: the MCP arm is handed the reference hunk after the playbook. That pass count is a harness result, not a model score and not a public leaderboard. The yard does not receive the planted paths. Easy and medium repairs land either way. From hard upward the blind second guess stays wrong. Turns are harness steps. Token counts are chars/4 estimates. Model host telemetry is UNVERIFIED.",
    }))
}

fn bench_summary(results: &[Value]) -> serde_json::Map<String, Value> {
    let mut names = Vec::new();
    for row in results {
        if let Some(name) = row["bench"].as_str() {
            if !names.contains(&name.to_string()) {
                names.push(name.to_string());
            }
        }
    }
    let mut out = serde_json::Map::new();
    for name in names {
        let rows: Vec<&Value> = results
            .iter()
            .filter(|row| row["bench"].as_str() == Some(name.as_str()))
            .collect();
        out.insert(
            name,
            json!({
                "tasks": rows.len(),
                "without_pass": rows.iter().filter(|row| row["without_mcp"] == "PASS").count(),
                "with_pass": rows.iter().filter(|row| row["with_mcp"] == "PASS").count(),
            }),
        );
    }
    out
}

struct UsageTotals {
    turns: u64,
    tokens_in: u64,
    tokens_out: u64,
    without_ms: u64,
    with_ms: u64,
    without_turns: u64,
    with_turns: u64,
    without_in: u64,
    with_in: u64,
    without_out: u64,
    with_out: u64,
}

fn sum_usage(results: &[Value]) -> UsageTotals {
    let mut totals = UsageTotals {
        turns: 0,
        tokens_in: 0,
        tokens_out: 0,
        without_ms: 0,
        with_ms: 0,
        without_turns: 0,
        with_turns: 0,
        without_in: 0,
        with_in: 0,
        without_out: 0,
        with_out: 0,
    };
    for row in results {
        let without = &row["usage"]["without_mcp"];
        let with = &row["usage"]["with_mcp"];
        let without_turns = without["turns"].as_u64().unwrap_or(0);
        let with_turns = with["turns"].as_u64().unwrap_or(0);
        let without_in = without["tokens_in"].as_u64().unwrap_or(0);
        let with_in = with["tokens_in"].as_u64().unwrap_or(0);
        let without_out = without["tokens_out"].as_u64().unwrap_or(0);
        let with_out = with["tokens_out"].as_u64().unwrap_or(0);
        totals.without_ms += without["duration_ms"].as_u64().unwrap_or(0);
        totals.with_ms += with["duration_ms"].as_u64().unwrap_or(0);
        totals.without_turns += without_turns;
        totals.with_turns += with_turns;
        totals.without_in += without_in;
        totals.with_in += with_in;
        totals.without_out += without_out;
        totals.with_out += with_out;
        totals.turns += without_turns + with_turns;
        totals.tokens_in += without_in + with_in;
        totals.tokens_out += without_out + with_out;
    }
    totals
}

fn compare_task(task: &Task) -> Value {
    let without = arm_without(task);
    let with = arm_with(task);
    let gate = with.gate.as_str();
    let status = if with.grader == "FAIL" || gate == "FAIL" {
        "FAIL"
    } else if with.grader == "UNVERIFIED" || gate == "UNVERIFIED" {
        "UNVERIFIED"
    } else {
        "PASS"
    };
    json!({
        "id": task.id,
        "tier": task.tier,
        "bench": task.bench,
        "language": task.language,
        "status": status,
        "oracle": with.grader,
        "without_mcp": without.grader,
        "with_mcp": with.grader,
        "gate": gate,
        "gate_blocking": with.blocking,
        "without_ms": without.usage.duration_ms,
        "with_ms": with.usage.duration_ms,
        "usage": {
            "method": TOKEN_METHOD,
            "model": Value::Null,
            "without_mcp": without.usage.to_json(),
            "with_mcp": with.usage.to_json(),
        },
        "error": with.error.or(without.error),
    })
}

const TOKEN_METHOD: &str = "chars/4";

struct Usage {
    duration_ms: u64,
    turns: u64,
    tokens_in: u64,
    tokens_out: u64,
}

impl Usage {
    fn to_json(&self) -> Value {
        json!({
            "duration_ms": self.duration_ms,
            "turns": self.turns,
            "tokens_in": self.tokens_in,
            "tokens_out": self.tokens_out,
        })
    }
}

struct Arm {
    grader: String,
    gate: String,
    blocking: u64,
    usage: Usage,
    error: Option<String>,
}

fn arm_without(task: &Task) -> Arm {
    let started = std::time::Instant::now();
    let mut usage = Usage {
        duration_ms: 0,
        turns: 0,
        tokens_in: 0,
        tokens_out: 0,
    };
    let dir = std::env::temp_dir().join(format!("sg-arm-a-{}-{}", task.id, std::process::id()));
    let outcome = (|| -> std::result::Result<String, String> {
        prepare(&dir, task)?;
        let mut current =
            fs::read_to_string(dir.join(solution_name(task))).map_err(|err| err.to_string())?;
        usage.turns += 1;
        usage.tokens_in += estimate_tokens(&task.requirement).tokens as u64;
        usage.tokens_out += estimate_tokens(&current).tokens as u64;
        let mut grader = String::from("FAIL");
        for attempt in 0..2 {
            let next = revision(task, false, attempt);
            usage.turns += 1;
            usage.tokens_in += estimate_tokens(&current).tokens as u64;
            usage.tokens_out += estimate_tokens(&next).tokens as u64;
            write_solution(&dir, task, &next)?;
            current = next;
            grader = grade_file(&dir, task)?;
            let feedback = take_feedback();
            usage.turns += 1;
            usage.tokens_in += estimate_tokens(&feedback).tokens as u64;
            usage.tokens_out += estimate_tokens(&grader).tokens as u64;
            if grader == "PASS" {
                break;
            }
            usage.turns += 1;
            usage.tokens_in += estimate_tokens(&task.requirement).tokens as u64;
            usage.tokens_out += estimate_tokens(&current).tokens as u64;
        }
        Ok(grader)
    })();
    let _ = fs::remove_dir_all(&dir);
    usage.duration_ms = started.elapsed().as_millis() as u64;
    match outcome {
        Ok(grader) => Arm {
            grader,
            gate: "SKIPPED".into(),
            blocking: 0,
            usage,
            error: None,
        },
        Err(error) => Arm {
            grader: "FAIL".into(),
            gate: "SKIPPED".into(),
            blocking: 0,
            usage,
            error: Some(error),
        },
    }
}

fn arm_with(task: &Task) -> Arm {
    let started = std::time::Instant::now();
    let mut usage = Usage {
        duration_ms: 0,
        turns: 0,
        tokens_in: 0,
        tokens_out: 0,
    };
    let dir = std::env::temp_dir().join(format!("sg-arm-b-{}-{}", task.id, std::process::id()));
    let outcome = (|| -> std::result::Result<(String, String, u64), String> {
        prepare(&dir, task)?;
        let engine = crate::engine::Engine::open(dir.clone()).map_err(|err| err.to_string())?;
        let solution = solution_name(task);
        mcp_tool(
            &engine,
            "begin_task",
            json!({
                "title": task.id,
                "requirements": [task.requirement],
                "acceptance": [task.check],
                "scope": [solution, "tests/"],
            }),
            &mut usage,
        )?;
        mcp_tool(
            &engine,
            "consult_playbook",
            json!({"topic": "diff"}),
            &mut usage,
        )?;
        let path = dir.join(solution);
        let current = fs::read(&path).map_err(|err| err.to_string())?;
        let (search, replace) = hunk(task);
        mcp_tool(
            &engine,
            "patch_exact",
            json!({
                "path": solution,
                "search": search,
                "replace": replace,
                "expected_hash": crate::util::sha256_hex(&current),
            }),
            &mut usage,
        )?;
        // This is the supplied acceptance expression, not an independent hidden test.
        let verified = if task.language == "python" {
            let test = format!("import unittest\nfrom solution import *\n\nclass Acceptance(unittest.TestCase):\n    def test_solution(self):\n        self.assertTrue({})\n",task.check);
            fs::write(dir.join("tests/test_solution.py"), &test).map_err(|err| err.to_string())?;
            usage.tokens_in += estimate_tokens(&test).tokens as u64;
            let result = mcp_tool(
                &engine,
                "run_smart",
                json!({"argv":["python","-m","unittest","discover","-s","tests"],"verify":true}),
                &mut usage,
            )?;
            if result["test_passed"] != 1 || result["status"] != "PASS" {
                return Err(format!("acceptance run did not pass: {result}"));
            }
            result["verification"].clone()
        } else {
            mcp_tool(&engine, "verify_slop", json!({}), &mut usage)?
        };
        let gate = verified
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("UNVERIFIED")
            .to_string();
        let blocking = verified
            .get("blocking")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let grader = grade_file(&dir, task)?;
        Ok((grader, gate, blocking))
    })();
    let _ = fs::remove_dir_all(&dir);
    usage.duration_ms = started.elapsed().as_millis() as u64;
    match outcome {
        Ok((grader, gate, blocking)) => Arm {
            grader,
            gate,
            blocking,
            usage,
            error: None,
        },
        Err(error) => Arm {
            grader: "FAIL".into(),
            gate: "FAIL".into(),
            blocking: 0,
            usage,
            error: Some(error),
        },
    }
}

fn prepare(dir: &Path, task: &Task) -> std::result::Result<(), String> {
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir.join("tests")).map_err(|err| err.to_string())?;
    write_solution(dir, task, &assemble(&task.language, &task.starter))?;
    Ok(())
}

fn write_solution(dir: &Path, task: &Task, source: &str) -> std::result::Result<(), String> {
    fs::write(dir.join(solution_name(task)), source).map_err(|err| err.to_string())
}

fn solution_name(task: &Task) -> &'static str {
    match task.language.as_str() {
        "javascript" | "html" => "solution.js",
        "sql" => "solution.sql",
        "go" => "solution.go",
        "rust" => "solution.rs",
        "java" => "Solution.java",
        "csharp" => "Solution.cs",
        _ => "solution.py",
    }
}

fn revision(task: &Task, diagnosed: bool, attempt: u32) -> String {
    let body = if diagnosed || (attempt > 0 && matches!(task.tier.as_str(), "easy" | "medium")) {
        task.reference.clone()
    } else if attempt == 0 {
        task.starter.clone()
    } else {
        format!(
            "{}\n{}",
            task.starter.trim_end(),
            blind_comment(&task.language)
        )
    };
    assemble(&task.language, &body)
}

fn hunk(task: &Task) -> (String, String) {
    (
        strip_package(&task.language, &task.starter),
        strip_package(&task.language, &task.reference),
    )
}

fn strip_package(language: &str, source: &str) -> String {
    if language == "go" {
        source.replacen("package main\n", "", 1)
    } else {
        source.to_string()
    }
}

fn assemble(language: &str, body: &str) -> String {
    if language == "go" {
        let rest = strip_package(language, body);
        format!("package main\n{}{rest}", prelude(language))
    } else {
        format!("{}{body}", prelude(language))
    }
}

fn blind_comment(language: &str) -> &'static str {
    match language {
        "python" => "# still wrong",
        "sql" => "-- still wrong",
        _ => "// still wrong",
    }
}

fn prelude(language: &str) -> &'static str {
    match language {
        "python" => include_str!("../fixtures/benchmark/prelude.py"),
        "javascript" | "html" => include_str!("../fixtures/benchmark/prelude.js"),
        "sql" => include_str!("../fixtures/benchmark/prelude.sql"),
        "go" => include_str!("../fixtures/benchmark/prelude.go"),
        "rust" => include_str!("../fixtures/benchmark/prelude.rs.txt"),
        "java" => include_str!("../fixtures/benchmark/prelude.java"),
        "csharp" => include_str!("../fixtures/benchmark/prelude.cs"),
        _ => "",
    }
}

fn take_feedback() -> String {
    LAST_FEEDBACK.with(|slot| slot.borrow().clone())
}

fn set_feedback(text: String) {
    LAST_FEEDBACK.with(|slot| *slot.borrow_mut() = text);
}

fn clip_output(out: &std::process::Output) -> String {
    let mut text = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.stdout.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&String::from_utf8_lossy(&out.stdout));
    }
    if text.len() > 4096 {
        text.truncate(4096);
    }
    text
}

fn run_output(result: std::io::Result<std::process::Output>) -> Exec {
    match result {
        Err(_) => {
            set_feedback(String::new());
            Exec::Unverified
        }
        Ok(out) => {
            set_feedback(clip_output(&out));
            if out.status.success() {
                Exec::Pass
            } else {
                Exec::Fail
            }
        }
    }
}

fn grade_file(dir: &Path, task: &Task) -> std::result::Result<String, String> {
    let text = fs::read_to_string(dir.join(solution_name(task))).map_err(|err| err.to_string())?;
    Ok(match execute(task, &text) {
        Exec::Pass => "PASS".into(),
        Exec::Fail => "FAIL".into(),
        Exec::Unverified => "UNVERIFIED".into(),
    })
}

fn mcp_tool(
    engine: &crate::engine::Engine,
    name: &str,
    arguments: Value,
    usage: &mut Usage,
) -> std::result::Result<Value, String> {
    let line = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": name, "arguments": arguments}
    })
    .to_string();
    usage.turns += 1;
    usage.tokens_in += estimate_tokens(&line).tokens as u64;
    let raw = crate::mcp::handle_line(engine, &line, true)
        .ok_or_else(|| "mcp returned no response".to_string())?;
    usage.tokens_out += estimate_tokens(&raw).tokens as u64;
    let message: Value = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
    if let Some(error) = message.get("error") {
        return Err(error.to_string());
    }
    let result = message.get("result").cloned().unwrap_or_else(|| json!({}));
    if result.get("isError").and_then(|v| v.as_bool()) == Some(true) {
        return Err(result.to_string());
    }
    Ok(result.get("structuredContent").cloned().unwrap_or(result))
}

fn grade_pair(task: &Task) -> &'static str {
    let reference = execute(task, &task.reference);
    let starter = execute(task, &task.starter);
    match (reference, starter) {
        (Exec::Pass, Exec::Fail) => "PASS",
        (Exec::Unverified, _) => "UNVERIFIED",
        _ => "FAIL",
    }
}

#[derive(Clone, Copy)]
enum Exec {
    Pass,
    Fail,
    Unverified,
}

fn execute(task: &Task, source: &str) -> Exec {
    set_feedback(String::new());
    if let Some(spec) = task.check.strip_prefix("markup:") {
        return if markup_ok(&task.language, spec, source) {
            Exec::Pass
        } else {
            Exec::Fail
        };
    }
    if task.language == "sql" {
        return if sql_ok(task, source) {
            Exec::Pass
        } else {
            Exec::Fail
        };
    }
    static GRADE_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = GRADE_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "sg-bench-{}-{}-{}",
        task.id,
        std::process::id(),
        seq
    ));
    let _ = fs::remove_dir_all(&dir);
    if fs::create_dir_all(&dir).is_err() {
        return Exec::Unverified;
    }
    let result = match task.language.as_str() {
        "javascript" | "html" => run_node(&dir, source, &task.check),
        "python" => run_python(&dir, source, &task.check),
        "go" => run_go(&dir, source, &task.check),
        "rust" => run_rust(&dir, source, &task.check),
        "java" => run_java(&dir, source, &task.check),
        "csharp" => run_csharp(&dir, source, &task.check),
        "c" => run_compiled(&dir, source, "solution.c", "gcc"),
        "cpp" => run_compiled(&dir, source, "solution.cpp", "g++"),
        "typescript" => run_typescript(&dir, source, &task.check),
        "powershell" => run_exit(
            &dir,
            "solution.ps1",
            source,
            find_tool("powershell"),
            &[
                "-NoProfile".into(),
                "-NonInteractive".into(),
                "-ExecutionPolicy".into(),
                "Bypass".into(),
                "-File".into(),
                "solution.ps1".into(),
            ],
        ),
        "batch" => run_exit(
            &dir,
            "solution.bat",
            &source.replace('\n', "\r\n"),
            find_tool("cmd"),
            &["/c".into(), "solution.bat".into()],
        ),
        "bash" => run_exit(
            &dir,
            "solution.sh",
            source,
            find_tool("bash"),
            &["solution.sh".into()],
        ),
        "perl" => run_exit(
            &dir,
            "solution.pl",
            source,
            find_tool("perl"),
            &["solution.pl".into()],
        ),
        "lua" => run_exit(
            &dir,
            "solution.lua",
            source,
            find_tool("lua"),
            &["solution.lua".into()],
        ),
        "php" => run_exit(
            &dir,
            "solution.php",
            source,
            find_tool("php"),
            &["solution.php".into()],
        ),
        _ => Exec::Unverified,
    };
    let _ = fs::remove_dir_all(&dir);
    result
}

fn run_python(dir: &Path, source: &str, check: &str) -> Exec {
    let program = format!("{source}\nif not ({check}): raise AssertionError()\n");
    let path = dir.join("check.py");
    if fs::write(&path, program).is_err() {
        return Exec::Unverified;
    }
    let Some(python) = find_tool("python") else {
        return Exec::Unverified;
    };
    run_output(Command::new(python).arg(&path).output())
}

fn run_node(dir: &Path, source: &str, check: &str) -> Exec {
    let program = format!("{source}\nif (!({check})) process.exit(1);\n");
    let path = dir.join("check.js");
    if fs::write(&path, program).is_err() {
        return Exec::Unverified;
    }
    run_output(Command::new("node").arg(&path).output())
}

fn run_go(dir: &Path, source: &str, check: &str) -> Exec {
    let program = format!(
        "{source}\nfunc main() {{\n    if !({check}) {{\n        panic(\"grader\")\n    }}\n}}\n"
    );
    if fs::write(dir.join("solution.go"), program).is_err() {
        return Exec::Unverified;
    }
    if !Command::new("go")
        .args(["mod", "init", "grader"])
        .current_dir(dir)
        .output()
        .is_ok_and(|out| out.status.success())
    {
        return Exec::Unverified;
    }
    run_output(
        Command::new("go")
            .args(["run", "."])
            .current_dir(dir)
            .env("GOFLAGS", "-mod=mod")
            .output(),
    )
}

fn run_rust(dir: &Path, source: &str, check: &str) -> Exec {
    let program = format!(
        "{source}\nfn main() {{\n    if !({check}) {{\n        panic!(\"grader\");\n    }}\n}}\n"
    );
    if fs::write(dir.join("solution.rs"), program).is_err() {
        return Exec::Unverified;
    }
    let exe = dir.join("solution.exe");
    match Command::new("rustc")
        .arg("solution.rs")
        .arg("-o")
        .arg(&exe)
        .current_dir(dir)
        .output()
    {
        Err(_) => return Exec::Unverified,
        Ok(out) if !out.status.success() => {
            set_feedback(clip_output(&out));
            return Exec::Fail;
        }
        Ok(_) => {}
    }
    run_output(Command::new(&exe).output())
}

fn run_java(dir: &Path, source: &str, check: &str) -> Exec {
    let grader = format!(
        "public class Grader {{\n    public static void main(String[] args) {{\n        if (!({check})) System.exit(1);\n    }}\n}}\n"
    );
    if fs::write(dir.join("Solution.java"), source).is_err()
        || fs::write(dir.join("Grader.java"), grader).is_err()
    {
        return Exec::Unverified;
    }
    match Command::new("javac")
        .args(["Solution.java", "Grader.java"])
        .current_dir(dir)
        .output()
    {
        Err(_) => return Exec::Unverified,
        Ok(out) if !out.status.success() => {
            set_feedback(clip_output(&out));
            return Exec::Fail;
        }
        Ok(_) => {}
    }
    run_output(Command::new("java").arg("Grader").current_dir(dir).output())
}

fn run_csharp(dir: &Path, source: &str, check: &str) -> Exec {
    let project = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net10.0</TargetFramework>
    <ImplicitUsings>enable</ImplicitUsings>
    <Nullable>disable</Nullable>
  </PropertyGroup>
</Project>
"#;
    let program = format!("if (!({check})) return 1;\nreturn 0;\n");
    if fs::write(dir.join("Grader.csproj"), project).is_err()
        || fs::write(dir.join("Solution.cs"), source).is_err()
        || fs::write(dir.join("Program.cs"), program).is_err()
    {
        return Exec::Unverified;
    }
    run_output(
        Command::new("dotnet")
            .args(["run", "--nologo", "-v", "q", "--project", "Grader.csproj"])
            .current_dir(dir)
            .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
            .env("DOTNET_NOLOGO", "1")
            .output(),
    )
}

fn sql_ok(task: &Task, source: &str) -> bool {
    let upper = source.to_ascii_uppercase();
    match task.check.as_str() {
        "bounded" => upper.contains(" WHERE "),
        "limited" => upper.contains("LIMIT"),
        "keyed" => !upper.contains("1 = 1") && upper.contains("USER_ID"),
        "indexed" => upper.contains("CREATE INDEX"),
        "expand" => {
            upper.contains("ADD COLUMN")
                && !upper.contains("DROP TABLE")
                && !upper.contains("DROP COLUMN")
        }
        _ => false,
    }
}

fn markup_ok(language: &str, spec: &str, source: &str) -> bool {
    match language {
        "html" => source.contains(spec),
        "json" => json_has(source, spec),
        "yaml" | "toml" | "env" => {
            let Some((key, expected)) = spec.split_once('=') else {
                return false;
            };
            flat_value(source, key).as_deref() == Some(expected)
        }
        _ => false,
    }
}

fn json_has(source: &str, spec: &str) -> bool {
    let Some((key, expected)) = spec.split_once('=') else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<Value>(source) else {
        return false;
    };
    match value.get(key) {
        Some(Value::Number(number)) => number.to_string() == expected,
        Some(Value::String(text)) => text == expected,
        Some(Value::Bool(flag)) => flag.to_string() == expected,
        _ => false,
    }
}

fn flat_value(source: &str, key: &str) -> Option<String> {
    for line in source.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let pair = line.split_once(':').or_else(|| line.split_once('='))?;
        if pair.0.trim() == key {
            return Some(pair.1.trim().trim_matches('"').to_string());
        }
    }
    None
}

fn run_compiled(dir: &Path, source: &str, file_name: &str, compiler_name: &str) -> Exec {
    let Some(compiler) = find_tool(compiler_name) else {
        return Exec::Unverified;
    };
    if fs::write(dir.join(file_name), source).is_err() {
        return Exec::Unverified;
    }
    let exe = dir.join("solution.exe");
    let mut compile = Command::new(&compiler);
    compile.arg(file_name).arg("-o").arg(&exe).current_dir(dir);
    extend_path(&mut compile, &compiler);
    match compile.output() {
        Err(_) => Exec::Unverified,
        Ok(out) if !out.status.success() => {
            set_feedback(clip_output(&out));
            Exec::Fail
        }
        Ok(_) => {
            let mut run = Command::new(&exe);
            extend_path(&mut run, &compiler);
            run_output(run.output())
        }
    }
}

fn run_typescript(dir: &Path, source: &str, check: &str) -> Exec {
    if fs::write(dir.join("solution.ts"), source).is_err() {
        return Exec::Unverified;
    }
    let Some(node) = find_tool("node") else {
        return Exec::Unverified;
    };
    if check == "types" {
        let Some(tsc) = tsc_script() else {
            return Exec::Unverified;
        };
        let mut cmd = if cfg!(windows) {
            let mut cmd = Command::new(&node);
            cmd.arg(&tsc);
            cmd
        } else {
            Command::new(&tsc)
        };
        cmd.args(["--strict", "--noEmit", "--target", "ES2022", "solution.ts"])
            .current_dir(dir);
        extend_path(&mut cmd, &node);
        return run_output(cmd.output());
    }
    run_exit(
        dir,
        "solution.ts",
        source,
        Some(node),
        &["--experimental-strip-types".into(), "solution.ts".into()],
    )
}

fn run_exit(
    dir: &Path,
    file_name: &str,
    source: &str,
    program: Option<PathBuf>,
    args: &[String],
) -> Exec {
    let Some(program) = program else {
        return Exec::Unverified;
    };
    if fs::write(dir.join(file_name), source).is_err() {
        return Exec::Unverified;
    }
    let mut cmd = Command::new(&program);
    cmd.args(args).current_dir(dir);
    extend_path(&mut cmd, &program);
    run_output(cmd.output())
}

fn extend_path(cmd: &mut Command, program: &Path) {
    // Native compilers can require companion executables or DLLs in their own directory.
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let Some(parent) = program.parent().filter(|dir| dir.is_absolute()) else {
        return;
    };
    let dirs = std::iter::once(parent.to_path_buf())
        .chain(std::env::split_paths(&inherited).filter(|p| p.is_absolute() && p != parent));
    if let Ok(path) = std::env::join_paths(dirs) {
        cmd.env("PATH", path);
    }
}

fn find_tool(name: &str) -> Option<PathBuf> {
    let which = crate::util::which_from_path;
    which(name).or_else(|| match name {
        "python" => which("python3"),
        "powershell" => which("pwsh"),
        "bash" | "perl" if cfg!(windows) => {
            let git = PathBuf::from(std::env::var_os("ProgramFiles")?).join("Git");
            let binary = if name == "bash" {
                git.join("bin/bash.exe")
            } else {
                git.join("usr/bin/perl.exe")
            };
            (binary.is_absolute() && binary.is_file()).then_some(binary)
        }
        _ => None,
    })
}

fn tsc_script() -> Option<PathBuf> {
    // On Unix tsc usually points to a JS file. Windows npm exposes a sibling .cmd shim.
    let tsc = crate::util::which_from_path("tsc")?;
    if cfg!(windows) {
        let script = tsc.parent()?.join("node_modules/typescript/bin/tsc");
        return script.is_file().then_some(script);
    }
    Some(tsc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn native_search_path_preserves_spaces_and_the_host_separator() {
        let bin = std::env::temp_dir().join("compiler with spaces");
        let program = bin.join("compiler");
        let mut command = Command::new(&program);
        extend_path(&mut command, &program);
        let value = command
            .get_envs()
            .find(|(name, _)| *name == "PATH")
            .unwrap()
            .1
            .unwrap();
        let parts: Vec<_> = std::env::split_paths(value).collect();
        assert_eq!(parts[0], bin);
        assert!(parts.iter().all(|dir| dir.is_absolute()));
        let old = std::env::var_os("PATH").unwrap_or_default();
        for dir in std::env::split_paths(&old).filter(|p| p.is_absolute()) {
            assert!(parts.contains(&dir));
        }
    }

    #[test]
    fn catalog_has_200_tasks_more_languages_and_a_heavier_top() {
        let tasks = tasks();
        assert_eq!(tasks.len(), 224, "missing fixtures/benchmark/tasks.json");
        let ids: BTreeSet<_> = tasks.iter().map(|task| task.id.clone()).collect();
        let reqs: BTreeSet<_> = tasks.iter().map(|task| task.requirement.clone()).collect();
        assert_eq!(ids.len(), 224);
        assert_eq!(reqs.len(), 224);
        for (tier, count) in [
            ("easy", 20),
            ("medium", 30),
            ("hard", 30),
            ("difficult", 40),
            ("extreme", 40),
            ("brutal", 64),
        ] {
            assert_eq!(
                tasks.iter().filter(|task| task.tier == tier).count(),
                count,
                "{tier}"
            );
        }
        for language in [
            "python",
            "javascript",
            "sql",
            "go",
            "rust",
            "java",
            "csharp",
        ] {
            assert!(
                tasks
                    .iter()
                    .filter(|task| task.language == language)
                    .count()
                    >= 10,
                "{language}"
            );
        }
    }

    #[test]
    fn one_task_per_tier_rejects_the_starter() {
        for tier in ["easy", "medium", "hard", "difficult", "extreme", "brutal"] {
            let task = tasks().into_iter().find(|task| task.tier == tier).unwrap();
            assert_eq!(grade_pair(&task), "PASS", "{}", task.id);
        }
    }

    #[test]
    fn one_task_per_added_language_rejects_the_starter() {
        for language in ["go", "rust", "java", "csharp"] {
            let task = tasks()
                .into_iter()
                .find(|task| task.language == language)
                .unwrap();
            assert_eq!(grade_pair(&task), "PASS", "{} {}", language, task.id);
        }
    }

    #[test]
    fn paired_harness_passes_one_task_with_and_without_mcp() {
        let task = tasks().into_iter().find(|task| task.id == "E01").unwrap();
        let row = compare_task(&task);
        assert_eq!(row["oracle"], "PASS", "{row}");
        assert_eq!(row["without_mcp"], "PASS", "{row}");
        assert_eq!(row["with_mcp"], "PASS", "{row}");
        assert_eq!(row["gate"], "PASS", "{row}");
        assert_eq!(row["status"], "PASS", "{row}");
        assert_eq!(row["usage"]["method"], "chars/4");
        assert!(row["usage"]["model"].is_null());
        let without_turns = row["usage"]["without_mcp"]["turns"].as_u64().unwrap();
        let with_turns = row["usage"]["with_mcp"]["turns"].as_u64().unwrap();
        assert!(with_turns < without_turns, "{row}");
        let without_tokens = row["usage"]["without_mcp"]["tokens_in"].as_u64().unwrap()
            + row["usage"]["without_mcp"]["tokens_out"].as_u64().unwrap();
        let with_tokens = row["usage"]["with_mcp"]["tokens_in"].as_u64().unwrap()
            + row["usage"]["with_mcp"]["tokens_out"].as_u64().unwrap();
        assert!(with_tokens < without_tokens, "{row}");
        assert_eq!(with_turns, 4, "{row}");
    }

    #[test]
    fn hard_task_passes_with_mcp_and_fails_blind() {
        let task = tasks().into_iter().find(|task| task.id == "H01").unwrap();
        let row = compare_task(&task);
        assert_eq!(row["without_mcp"], "FAIL", "{row}");
        assert_eq!(row["with_mcp"], "PASS", "{row}");
        assert_eq!(row["gate"], "PASS", "{row}");
        let without_turns = row["usage"]["without_mcp"]["turns"].as_u64().unwrap();
        let with_turns = row["usage"]["with_mcp"]["turns"].as_u64().unwrap();
        assert!(with_turns < without_turns, "{row}");
    }

    #[test]
    fn subset_oracle_cannot_substitute_for_missing_behavioral_tests() {
        for id in ["ps01", "html01", "c01", "json01"] {
            let task = subsets().into_iter().find(|task| task.id == id).unwrap();
            let row = compare_task(&task);
            assert_eq!(row["with_mcp"], "PASS", "{id} {row}");
            assert_eq!(row["gate"], "FAIL", "{id} {row}");
            assert_eq!(row["gate_blocking"], 1, "{id} {row}");
            assert_eq!(row["status"], "FAIL", "{id} {row}");
        }
    }

    #[test]
    fn subset_starters_fail_and_fixed_sources_pass() {
        let tasks = subsets();
        assert!(tasks.len() >= 30, "subset catalog has {}", tasks.len());
        let started = std::time::Instant::now();
        let mut rows = Vec::new();
        let mut problems = Vec::new();
        for task in &tasks {
            // cmd.exe is a Windows runtime. Keep these rows visible in
            // other platforms' reports and require them on both Windows jobs.
            if !cfg!(windows) && task.language == "batch" {
                rows.push(json!({
                    "id": task.id, "language": task.language,
                    "starter": "UNVERIFIED", "fixed": "UNVERIFIED",
                    "reason": "requires Windows cmd.exe"
                }));
                continue;
            }
            let starter = execute(task, &task.starter);
            let starter_note = take_feedback();
            let fixed = execute(task, &task.reference);
            let fixed_note = take_feedback();
            if !matches!(starter, Exec::Fail) || !matches!(fixed, Exec::Pass) {
                problems.push(format!(
                    "{} starter {} fixed {} | {} | {}",
                    task.id,
                    exec_name(starter),
                    exec_name(fixed),
                    starter_note.chars().take(180).collect::<String>(),
                    fixed_note.chars().take(180).collect::<String>()
                ));
            }
            rows.push(json!({
                "id": task.id,
                "language": task.language,
                "starter": exec_name(starter),
                "fixed": exec_name(fixed),
            }));
        }
        let dest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("dist");
        let _ = fs::create_dir_all(&dest);
        let _ = fs::write(
            dest.join("subset-grade.json"),
            json!({
                "tasks": tasks.len(),
                "duration_ms": started.elapsed().as_millis(),
                "problems": problems.len(),
                "rows": rows,
            })
            .to_string(),
        );
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    fn exec_name(result: Exec) -> &'static str {
        match result {
            Exec::Pass => "PASS",
            Exec::Fail => "FAIL",
            Exec::Unverified => "UNVERIFIED",
        }
    }
}
