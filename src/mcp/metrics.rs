//! Opt-in, local diagnostic counters. Never persist user text, paths, commands,
//! exception messages or raw client identifiers. They are not gate evidence.
use super::Presentation;
use crate::util;
use serde_json::{json, Value};
use std::{fs::File, io::Write, path::Path, time::Duration};

pub(super) struct Recorder {
    file: File,
    session: String,
    sequence: u64,
    task: u64,
}

impl Recorder {
    pub fn open(root: &Path) -> Option<Self> {
        if std::env::var("SLOPGATE_METRICS").as_deref() != Ok("1") {
            return None;
        }
        let session =
            util::sha256_hex(format!("{}:{}", std::process::id(), util::rfc3339_now()).as_bytes())
                [..16]
                .to_owned();
        let path =
            util::resolve_inside(root, &format!(".slopgate/metrics-{session}.jsonl")).ok()?;
        let file = File::options()
            .create_new(true)
            .write(true)
            .open(path)
            .ok()?;
        Some(Self {
            file,
            session,
            sequence: 0,
            task: 0,
        })
    }

    pub fn record(
        &mut self,
        view: &Presentation,
        params: &Value,
        reply: &Value,
        mut row: Value,
        time: Duration,
    ) {
        if !row.is_object() || self.sequence >= 10000 {
            return;
        }
        if row["tool"] == "begin_task" && reply["isError"] == false {
            self.task += 1;
        }
        self.sequence += 1;
        row["session"] = json!(self.session);
        row["sequence"] = json!(self.sequence);
        row["task"] = json!(self.task);
        row["version"] = json!(env!("CARGO_PKG_VERSION"));
        row["utc"] = json!(util::rfc3339_now());
        row["client"] = json!(view.harness_type);
        if !view.model_hint.is_empty() && view.model_hint != "unknown" {
            row["model_hash"] = json!(&util::sha256_hex(view.model_hint.as_bytes())[..16]);
        }
        row["duration_ms"] = json!(time.as_millis());
        row["request_bytes"] = json!(params.to_string().len());
        row["response_bytes"] = json!(reply.to_string().len());
        if writeln!(self.file, "{row}").is_err() {
            self.sequence = 10000;
        }
    }
}

pub(super) fn facts(name: &str, args: &Value, body: &Value, error: bool) -> Value {
    let tool = if super::definitions().iter().any(|d| d["name"] == name) {
        name
    } else {
        "unknown"
    };
    let run = if body["run"].is_object() {
        &body["run"]
    } else {
        body
    };
    let status = if error {
        "tool_error"
    } else {
        run["status"]
            .as_str()
            .filter(|s| matches!(*s, "PASS" | "FAIL" | "REJECTED" | "UNVERIFIED" | "INTERNAL"))
            .unwrap_or("returned")
    };
    let mut data = json!({"tool":tool,"status":status});
    if error {
        data["error_code"] = body["code"].clone();
        data["retryable"] = body["retryable"].clone();
    }
    if name == "probe" && args["kind"] == "repair" && !error {
        data["detail"] = if args["full"] == true {
            json!("expanded")
        } else {
            args.get("detail").cloned().unwrap_or(json!("focused"))
        };
    }
    if matches!(name, "run_smart" | "patch_exact") {
        for k in ["test_passed", "test_failed", "outcome", "command_status"] {
            if !run[k].is_null() {
                data[k] = run[k].clone();
            }
        }
        if let Some(recovery) = run["recovery"].as_object() {
            data["reason"] = recovery.get("kind").cloned().unwrap_or(json!("unknown"));
            data["repeat"] = recovery.get("repeat").cloned().unwrap_or(json!(1));
        }
        if let Some(checks) = body["evaluation"]["contract_checks"].as_array() {
            data["retained"] = body["evaluation"]["retained"].clone();
            data["checks"] = json!(checks.len());
            data["survived"] = json!(checks.iter().filter(|c| c["outcome"] == "survived").count());
            data["inconclusive"] = json!(checks
                .iter()
                .filter(|c| c["outcome"] == "inconclusive")
                .count());
        }
    }
    data
}
