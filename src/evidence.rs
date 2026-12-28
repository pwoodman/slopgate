use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Result, SgError};
use crate::util::{self, sha256_hex};

pub const SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Pass,
    Fail,
    Unverified,
}

impl Status {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Fail => "FAIL",
            Self::Unverified => "UNVERIFIED",
        }
    }

    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Pass => 0,
            Self::Fail => 1,
            Self::Unverified => 2,
        }
    }

    pub fn parse(text: &str) -> Self {
        match text {
            "PASS" => Self::Pass,
            "FAIL" => Self::Fail,
            _ => Self::Unverified,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Receipt {
    pub schema: u32,
    pub id: String,
    pub task_id: String,
    pub created_at: String,
    pub kind: String,
    pub status: Status,
    pub tree_hash: String,
    pub policy_hash: String,
    pub command: Vec<String>,
    pub toolchain: String,
    pub hermetic: bool,
    pub inputs: Vec<String>,
    pub test_discovered: Option<u32>,
    pub test_passed: Option<u32>,
    pub test_failed: Option<u32>,
    pub exit: Option<i32>,
    pub duration_ms: u128,
    pub log_id: Option<String>,
    pub warnings: Vec<String>,
    pub invalidated: bool,
    pub invalidation_reason: Option<String>,
    /// SHA-256 of the receipt with this field empty. A mismatch is tampering.
    #[serde(default)]
    pub digest: String,
    #[serde(default, skip_serializing_if = "zero")]
    pub sequence: u64,
}

fn zero(n: &u64) -> bool {
    *n == 0
}

#[allow(clippy::too_many_arguments)]
pub fn bind(
    task_id: &str,
    kind: &str,
    status: Status,
    tree_hash: &str,
    policy_hash: &str,
    command: &[String],
    toolchain: &str,
    hermetic: bool,
    inputs: &[String],
    exit: Option<i32>,
    duration_ms: u128,
    log_id: Option<String>,
) -> Receipt {
    let id = sha256_hex(
        format!(
            "{task_id}|{kind}|{tree_hash}|{policy_hash}|{command:?}|{toolchain}|{exit:?}|{}",
            util::rfc3339_now()
        )
        .as_bytes(),
    );
    Receipt {
        schema: SCHEMA,
        id: id[..24].to_string(),
        task_id: task_id.to_string(),
        created_at: util::rfc3339_now(),
        kind: kind.to_string(),
        status,
        tree_hash: tree_hash.to_string(),
        policy_hash: policy_hash.to_string(),
        command: command.to_vec(),
        toolchain: toolchain.to_string(),
        hermetic,
        inputs: inputs.to_vec(),
        test_discovered: None,
        test_passed: None,
        test_failed: None,
        exit,
        duration_ms,
        log_id,
        warnings: Vec::new(),
        invalidated: false,
        invalidation_reason: None,
        digest: String::new(),
        sequence: 0,
    }
}

fn namespace(task: &str) -> String {
    if task.starts_with("task-") && task.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        format!("{task}__")
    } else {
        String::new()
    }
}

pub fn store(root: &Path, receipt: &Receipt) -> Result<()> {
    fs::create_dir_all(root)?;
    let dir = util::resolve_inside(root, ".slopgate/evidence")?;
    fs::create_dir_all(&dir)?;
    let prefix = namespace(&receipt.task_id);
    let mut copy = receipt.clone();
    if copy.sequence == 0 {
        let path = dir.join(format!("{prefix}sequence"));
        let n: u64 = if path.try_exists()? {
            util::read_json(&path)?
        } else {
            0
        };
        copy.sequence = n
            .checked_add(1)
            .ok_or_else(|| SgError::fail("sequence", "invalid evidence sequence"))?;
        util::write_json(&path, &copy.sequence)?;
    }
    let sealed = seal(&copy)?;
    util::write_json(&dir.join(format!("{prefix}{}.json", sealed.id)), &sealed)?;
    util::set_private_permissions(&dir.join(format!("{prefix}{}.json", sealed.id)))?;
    Ok(())
}

fn seal(receipt: &Receipt) -> Result<Receipt> {
    let mut sealed = receipt.clone();
    sealed.digest.clear();
    let bytes = serde_json::to_vec(&sealed)?;
    sealed.digest = sha256_hex(&bytes);
    Ok(sealed)
}

fn digest_matches(receipt: &Receipt) -> bool {
    if receipt.digest.is_empty() {
        return false;
    }
    let mut copy = receipt.clone();
    copy.digest.clear();
    let Ok(bytes) = serde_json::to_vec(&copy) else {
        return false;
    };
    util::ct_eq(&receipt.digest, &sha256_hex(&bytes))
}

pub fn load_all(root: &Path) -> Result<Vec<Receipt>> {
    read_receipts(root, None)
}
pub fn for_task(root: &Path, task: &str) -> Result<Vec<Receipt>> {
    read_receipts(root, Some(task))
}
fn read_receipts(root: &Path, task: Option<&str>) -> Result<Vec<Receipt>> {
    let dir = util::resolve_inside(root, ".slopgate/evidence")?;
    let prefix = namespace(task.unwrap_or(""));
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        if entry.path().extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if !entry.file_name().to_string_lossy().starts_with(&prefix) {
            continue;
        }
        if util::is_reparse_or_symlink(&entry.path()) {
            return Err(SgError::fail("evidence_tamper", "Linked receipt"));
        }
        match util::read_json::<Receipt>(&entry.path()) {
            Ok(mut receipt) if receipt.schema == SCHEMA => {
                if !prefix.is_empty()
                    && (Some(receipt.task_id.as_str()) != task
                        || format!("{prefix}{}.json", receipt.id)
                            != entry.file_name().to_string_lossy())
                {
                    return Err(SgError::fail(
                        "evidence_tamper",
                        "Receipt path or task mismatch",
                    ));
                }
                if !digest_matches(&receipt) {
                    receipt.invalidated = true;
                    receipt.invalidation_reason = Some("digest mismatch".into());
                }
                out.push(receipt);
            }
            Ok(_) => {
                return Err(SgError::fail(
                    "evidence_schema",
                    "unsupported evidence schema",
                ));
            }
            Err(err) => {
                return Err(SgError::fail(
                    "evidence_tamper",
                    format!("unreadable evidence {}: {err}", entry.path().display()),
                ));
            }
        }
    }
    out.sort_by(|a, b| {
        a.sequence
            .cmp(&b.sequence)
            .then(a.created_at.cmp(&b.created_at))
    });
    if !prefix.is_empty() {
        let counter = dir.join(format!("{prefix}sequence"));
        let count: u64 = if counter.try_exists()? {
            util::read_json(&counter)?
        } else {
            0
        };
        if count != out.len() as u64
            || out
                .iter()
                .enumerate()
                .any(|(i, r)| r.sequence != i as u64 + 1)
        {
            return Err(SgError::fail(
                "evidence_gap",
                "Receipt sequence contains missing or duplicate entries.",
            ));
        }
    }
    Ok(out)
}

pub fn invalidate_stale(receipts: &mut [Receipt], tree_hash: &str, policy_hash: &str) {
    for receipt in receipts.iter_mut() {
        if receipt.invalidated {
            continue;
        }
        if receipt.policy_hash != policy_hash {
            receipt.invalidated = true;
            receipt.invalidation_reason = Some("policy changed".into());
        } else if receipt.tree_hash != tree_hash && receipt_depends_on_tree(receipt) {
            receipt.invalidated = true;
            receipt.invalidation_reason = Some("source tree changed".into());
        }
    }
}

fn receipt_depends_on_tree(receipt: &Receipt) -> bool {
    !matches!(receipt.kind.as_str(), "doctor" | "docs")
}

pub fn fresh<'a>(
    receipts: &'a [Receipt],
    kind: &str,
    tree_hash: &str,
    policy_hash: &str,
) -> Option<&'a Receipt> {
    receipts.iter().rev().find(|receipt| {
        receipt.kind == kind
            && !receipt.invalidated
            && receipt.tree_hash == tree_hash
            && receipt.policy_hash == policy_hash
    })
}

pub fn aggregate(statuses: &[Status], required_missing: bool) -> Status {
    if statuses.contains(&Status::Fail) {
        Status::Fail
    } else if required_missing || statuses.contains(&Status::Unverified) {
        Status::Unverified
    } else {
        Status::Pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_tree_invalidates_test_receipt_not_a_fresh_match() {
        let mut receipt = bind(
            "t",
            "test",
            Status::Pass,
            "tree-a",
            "pol",
            &[],
            "cargo 1",
            true,
            &[],
            Some(0),
            1,
            None,
        );
        let mut all = vec![receipt.clone()];
        invalidate_stale(&mut all, "tree-b", "pol");
        assert!(all[0].invalidated);
        assert!(fresh(&all, "test", "tree-b", "pol").is_none());
        receipt.tree_hash = "tree-b".into();
        assert_eq!(
            aggregate(&[Status::Pass, Status::Unverified], false),
            Status::Unverified
        );
        assert_eq!(
            aggregate(&[Status::Fail, Status::Unverified], false),
            Status::Fail
        );
    }

    #[test]
    fn tampered_status_fails_the_digest() {
        let root = std::env::temp_dir().join(format!("sg-evid-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let receipt = bind(
            "t",
            "test",
            Status::Pass,
            "tree-a",
            "pol",
            &[],
            "cargo 1",
            true,
            &[],
            Some(0),
            1,
            None,
        );
        store(&root, &receipt).unwrap();
        let path = root
            .join(".slopgate")
            .join("evidence")
            .join(format!("{}.json", receipt.id));
        let text = fs::read_to_string(&path)
            .unwrap()
            .replace("\"PASS\"", "\"FAIL\"");
        fs::write(&path, text).unwrap();
        let loaded = load_all(&root).unwrap();
        assert!(loaded[0].invalidated);
        assert_eq!(
            loaded[0].invalidation_reason.as_deref(),
            Some("digest mismatch")
        );
        assert!(fresh(&loaded, "test", "tree-a", "pol").is_none());
        let _ = fs::remove_dir_all(&root);
    }
}
