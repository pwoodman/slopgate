//! Per-task review history. Only a complete green verification closes findings.
use crate::{
    rules::{Analysis, Finding, RuleReport},
    util, Result, Status,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Mutex,
};

#[derive(Default)]
pub(crate) struct CheckCache(Mutex<Option<(String, RuleReport)>>);
impl CheckCache {
    // Only the pure rule pass is memoized. Fresh discovery, receipts and file hashes
    // are checked on every verification. The process fixes the parser and rule code.
    pub fn evaluate(
        &self,
        analysis: &Analysis,
        tree: &str,
        task: &str,
        policy: &str,
    ) -> Result<(RuleReport, bool)> {
        let key = util::sha256_hex(&serde_json::to_vec(&(tree, task, policy, analysis))?);
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, r)) = slot.as_ref().filter(|(k, _)| k == &key) {
            return Ok((r.clone(), true));
        }
        let report = crate::rules::evaluate(analysis);
        *slot = (report.findings.len() <= 512).then(|| (key, report.clone()));
        Ok((report, false))
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Record {
    task: String,
    pending: BTreeMap<String, Value>,
    // Preserve categories through a later green check. Old ledgers hash identically.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    seen_blockers: BTreeSet<String>,
    closed: u64,
    signature: String,
    repeats: u32,
}
pub(crate) fn seen_blockers(root: &Path, task: &str) -> Result<BTreeSet<String>> {
    let path = util::resolve_inside(root, ".slopgate/findings.json")?;
    if path.is_file() {
        let record: Record = util::read_json(&path)?;
        if record.task == task {
            return Ok(record.seen_blockers);
        }
    }
    Ok(BTreeSet::new())
}

pub(crate) fn start(root: &Path, task: &str) -> Result<()> {
    util::write_json(
        &util::resolve_inside(root, ".slopgate/findings.json")?,
        &Record {
            task: task.into(),
            ..Record::default()
        },
    )
}
pub(crate) fn location(hit: &Finding, a: &Analysis) -> Value {
    let Some(file) = a.files.iter().find(|f| f.path == hit.path) else {
        return Value::Null;
    };
    let Some(line) = hit
        .line
        .checked_sub(1)
        .and_then(|n| file.text.lines().nth(n as usize))
    else {
        return Value::Null;
    };
    let text = util::redact(line);
    json!({"line":hit.line,"excerpt":text.chars().take(96).collect::<String>(),"line_sha256":util::sha256_hex(line.as_bytes())})
}

pub(crate) fn update(
    root: &Path,
    task: &str,
    report: &RuleReport,
    a: &Analysis,
    full: bool,
    missing: &Value,
) -> Result<(Value, String)> {
    let path = util::resolve_inside(root, ".slopgate/findings.json")?;
    let saved_bytes = if path.try_exists()? {
        Some(std::fs::read(&path)?)
    } else {
        None
    };
    let mut state: Record = if let Some(raw) = &saved_bytes {
        let saved: Value = serde_json::from_slice(raw)?;
        // Old versions overwrote the ledger with the discovery resource.
        // Only a fresh verification can establish a new finish binding.
        if saved.get("task").is_none()
            && saved["task_id"].is_string()
            && saved["findings"].is_array()
            && saved["ids"].is_array()
        {
            Record::default()
        } else {
            serde_json::from_value(saved)?
        }
    } else {
        Record::default()
    };
    if state.task != task {
        state = Record {
            task: task.into(),
            ..Default::default()
        };
    }
    let mut blockers = BTreeSet::new();
    for finding in report.findings.iter().filter(|f| f.blocking) {
        if full {
            state.seen_blockers.insert(finding.slug.clone());
        }
        let loc = location(finding, a);
        let key = util::sha256_hex(&serde_json::to_vec(&(
            &finding.slug,
            &finding.path,
            finding.line,
            &loc["line_sha256"],
        ))?);
        blockers.insert(key.clone());
        state.pending.insert(key,json!({"rule":finding.slug,"path":finding.path,"line":finding.line,"line_sha256":loc["line_sha256"]}));
    }
    if full && report.status == Status::Pass && report.blocking == 0 {
        state.closed += state.pending.len() as u64;
        state.pending.clear();
    }
    let stale = state.pending.len().saturating_sub(blockers.len());
    let signature = util::sha256_hex(&serde_json::to_vec(&(
        &blockers,
        missing,
        report.status.as_str(),
    ))?);
    if full {
        state.repeats = if report.status == Status::Pass {
            0
        } else if state.signature == signature {
            state.repeats.saturating_add(1)
        } else {
            1
        };
        state.signature = signature;
    }
    let summary = json!({"open":blockers.len(),"not_rechecked":stale,"resolved":state.closed,"repeats":state.repeats,"stalled":full && state.repeats>=3});
    let bytes = serde_json::to_vec_pretty(&state)?;
    if saved_bytes.as_deref() != Some(bytes.as_slice()) {
        util::atomic_write(&path, &bytes)?;
    }
    Ok((
        summary,
        format!("review:{}", util::sha256_hex(&serde_json::to_vec(&state)?)),
    ))
}
pub(crate) fn confirm(root: &Path, task: &str, inputs: &[String]) -> Result<()> {
    let path = util::resolve_inside(root, ".slopgate/findings.json")?;
    if path.is_file() {
        let state: Record = util::read_json(&path)?;
        let binding = format!("review:{}", util::sha256_hex(&serde_json::to_vec(&state)?));
        if state.task == task && state.pending.is_empty() && inputs.contains(&binding) {
            return Ok(());
        }
    }
    Err(crate::SgError::unverified(
        "review",
        "Unresolved or changed review. Run full verification.",
    ))
}

// A compact, read-only map. Signatures only, never a patch target.
pub(crate) fn outline(parsed: &crate::parse::ParseOut, budget: usize) -> String {
    let mut out = String::new();
    for sym in &parsed.symbols {
        let sig = util::redact(&sym.signature);
        let row = format!(
            "{}-{} {}\n",
            sym.start_line,
            sym.end_line,
            sig.lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(160)
                .collect::<String>()
        );
        if out.len() + row.len() > budget {
            break;
        }
        out.push_str(&row);
    }
    out
}
