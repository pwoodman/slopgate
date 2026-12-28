use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::util::{self, sha256_hex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheEntry {
    pub schema: u32,
    pub key: String,
    pub hermetic: bool,
    pub toolchain: String,
    pub inputs: Vec<String>,
    pub policy_hash: String,
    pub stored_at: String,
    pub body: serde_json::Value,
}

pub fn key(
    tool: &str,
    args: &str,
    inputs: &[String],
    policy_hash: &str,
    toolchain: &str,
) -> String {
    let mut material = format!("{tool}\n{args}\n{policy_hash}\n{toolchain}\n");
    for input in inputs {
        material.push_str(input);
        material.push('\n');
    }
    sha256_hex(material.as_bytes())
}

pub fn load(root: &Path, key: &str, hermetic: bool) -> Result<Option<CacheEntry>> {
    if !hermetic {
        return Ok(None);
    }
    let path = root
        .join(".slopgate")
        .join("cache")
        .join(format!("{key}.json"));
    if !path.is_file() {
        return Ok(None);
    }
    let entry: CacheEntry = util::read_json(&path)?;
    if !entry.hermetic || entry.key != key {
        return Ok(None);
    }
    Ok(Some(entry))
}

pub fn store(root: &Path, entry: &CacheEntry) -> Result<()> {
    if !entry.hermetic {
        return Ok(());
    }
    let dir = root.join(".slopgate").join("cache");
    fs::create_dir_all(&dir)?;
    util::write_json(&dir.join(format!("{}.json", entry.key)), entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_checks_are_not_cached() {
        let root = std::env::temp_dir().join(format!("sg-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let entry = CacheEntry {
            schema: 1,
            key: "abc".into(),
            hermetic: false,
            toolchain: "none".into(),
            inputs: vec![],
            policy_hash: "p".into(),
            stored_at: util::rfc3339_now(),
            body: serde_json::json!({"ok": true}),
        };
        store(&root, &entry).unwrap();
        assert!(load(&root, "abc", false).unwrap().is_none());
        let entry = CacheEntry {
            hermetic: true,
            key: key("fmt", "", &[], "p", "rustfmt"),
            ..entry
        };
        store(&root, &entry).unwrap();
        assert!(load(&root, &entry.key, true).unwrap().is_some());
        let _ = fs::remove_dir_all(&root);
    }
}
