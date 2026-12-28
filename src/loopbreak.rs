use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::util::{self, sha256_hex};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LoopState {
    pub schema: u32,
    #[serde(default)]
    pub recent: std::collections::VecDeque<String>,
    pub counts: BTreeMap<String, u32>,
    pub last_tree: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LoopDecision {
    pub fingerprint: String,
    pub repeats: u32,
    pub action: String,
    pub suggestion: String,
    pub escalation: EscalationPacket,
    pub improved: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EscalationPacket {
    pub route: &'static str,
    pub reason: String,
    pub automatic_model_call: bool,
}

pub fn fingerprint(command: &[String], patch_hash: &str, error_text: &str) -> String {
    let normalized = error_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(40)
        .collect::<Vec<_>>()
        .join("\n")
        .to_ascii_lowercase();
    static VOLATILE: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?ix)\b\d{4}-\d\d-\d\d[t\ ]\d\d:\d\d:\d\d(?:[.,]\d+)?(?:z|[+-]\d\d:\d\d)?|\b0x[0-9a-f]+\b|\bpid[\s:=]+\d+|\b\d+(?:\.\d+)?\s*(?:ns|us|ms|s|secs?|seconds?|minutes?)\b|\bline\s+\d+|:\d+(?::\d+)?\b|(?:[a-z]:)?[/\\](?:[^\s/\\]+[/\\])+").ok()
    });
    let normalized = VOLATILE.as_ref().map_or_else(
        || normalized.clone(),
        |r| r.replace_all(&normalized, "#").into_owned(),
    );
    sha256_hex(format!("{command:?}\n{patch_hash}\n{normalized}").as_bytes())
}

pub fn observe(
    root: &Path,
    command: &[String],
    patch_hash: &str,
    error_text: &str,
    tree_hash: &str,
) -> Result<LoopDecision> {
    let path = root.join(".slopgate").join("loops.json");
    let mut state = if path.is_file() {
        util::read_json::<LoopState>(&path)?
    } else {
        LoopState {
            schema: 1,
            ..LoopState::default()
        }
    };
    let ledger = util::resolve_inside(root, ".slopgate/current-findings.json")
        .ok()
        .and_then(|p| util::read_json::<serde_json::Value>(&p).ok());
    let finding_ids = ledger
        .as_ref()
        .and_then(|v| v.get("ids"))
        .map_or(String::new(), ToString::to_string);
    let fp = fingerprint(command, patch_hash, &format!("{finding_ids}\n{error_text}"));
    if state.recent.len() != state.counts.len() {
        state.recent = state.counts.keys().cloned().collect();
    }
    state.recent.retain(|id| id != &fp);
    state.recent.push_back(fp.clone());
    while state.recent.len() > 256 {
        if let Some(id) = state.recent.pop_front() {
            state.counts.remove(&id);
            state.last_tree.remove(&id);
        }
    }
    let repeats = state.counts.entry(fp.clone()).or_insert(0);
    *repeats = repeats.saturating_add(1);
    let count = *repeats;
    let previous = state.last_tree.insert(fp.clone(), tree_hash.to_string());
    let improved = previous.as_ref().map(|old| old != tree_hash);
    util::write_json(&path, &state)?;
    let (action, suggestion, route) = if count >= 3 {
        (
            "require_new_strategy",
            "The same failure fingerprint is unchanged. Choose a different diagnostic strategy or pass an explicit override. Do not repeat the same patch.",
            "elevated",
        )
    } else if count == 2 {
        (
            "consult_docs",
            "Repeated failure. Search local docs and the exact installed version before another edit. A minimal reproduction is appropriate.",
            "base",
        )
    } else {
        (
            "continue",
            "First observation of this failure fingerprint.",
            "cheap",
        )
    };
    Ok(LoopDecision {
        fingerprint: fp,
        repeats: count,
        action: action.into(),
        suggestion: suggestion.into(),
        escalation: EscalationPacket {
            route,
            reason: suggestion.into(),
            automatic_model_call: false,
        },
        improved,
    })
}

pub fn override_allowed(explicit: bool) -> bool {
    explicit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn third_identical_failure_demands_a_new_strategy() {
        let root = std::env::temp_dir().join(format!("sg-loop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".slopgate")).unwrap();
        let cmd = vec!["cargo".into(), "test".into()];
        let first = observe(&root, &cmd, "p", "error[E0425]: missing", "t1").unwrap();
        assert_eq!(first.action, "continue");
        assert!(!first.escalation.automatic_model_call);
        let second = observe(&root, &cmd, "p", "error[E0425]: missing", "t1").unwrap();
        assert_eq!(second.action, "consult_docs");
        let third = observe(&root, &cmd, "p", "error[E0425]: missing", "t1").unwrap();
        assert_eq!(third.action, "require_new_strategy");
        assert_eq!(third.escalation.route, "elevated");
        assert_eq!(third.improved, Some(false));
        let _ = std::fs::remove_dir_all(&root);
    }
}
