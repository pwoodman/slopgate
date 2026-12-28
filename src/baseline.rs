use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Result, SgError};
use crate::util::{self, sha256_hex};

pub const SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FileDisposition {
    Staged,
    Unstaged,
    Untracked,
    Deleted,
    Renamed,
    Committed,
    Clean,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileSnapshot {
    pub path: String,
    pub previous_path: Option<String>,
    pub disposition: FileDisposition,
    pub worktree_hash: Option<String>,
    pub index_hash: Option<String>,
    pub bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorktreeInfo {
    pub path: String,
    pub head: String,
    pub branch: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Baseline {
    pub schema: u32,
    pub captured_at: String,
    pub mode: String,
    pub head: Option<String>,
    pub merge_base: Option<String>,
    pub base_ref: Option<String>,
    pub branch_files: Vec<String>,
    pub files: Vec<FileSnapshot>,
    pub worktrees: Vec<WorktreeInfo>,
    pub hashes: BTreeMap<String, String>,
    pub preexisting_fingerprints: Vec<String>,
    pub notes: Vec<String>,
}

pub fn capture(root: &Path, mode: &str, base_ref: Option<&str>) -> Result<Baseline> {
    let mut notes = Vec::new();
    let head = git_ok(root, &["rev-parse", "HEAD"]);
    let mut merge_base = None;
    let mut branch_files = Vec::new();
    if let Some(base) = base_ref {
        match util::git(root, &["merge-base", "HEAD", base]) {
            Ok(out) if out.status == 0 => {
                let mb = out.stdout.trim().to_string();
                merge_base = Some(mb.clone());
                if let Ok(diff) = util::git(root, &["diff", "--name-only", "-z", &mb]) {
                    branch_files = split_z(&diff.stdout);
                }
            }
            Ok(out) => notes.push(format!("merge-base unavailable: {}", out.stderr.trim())),
            Err(err) => notes.push(err.message),
        }
    } else if mode == "merge-base" {
        return Err(SgError::fail(
            "base_ref_required",
            "merge-base mode requires base_ref",
        ));
    }

    let mut files = Vec::new();
    let mut hashes = BTreeMap::new();
    match util::git(root, &["status", "--porcelain=v1", "-z"]) {
        Ok(out) if out.status == 0 => {
            files = parse_porcelain(root, &out.stdout, &mut hashes)?;
        }
        Ok(out) => notes.push(format!("git status failed: {}", out.stderr.trim())),
        Err(err) => notes.push(err.message),
    }
    if head.is_none() {
        notes.push("no HEAD commit; untracked files are still hashed".into());
        if files.is_empty() {
            hash_untracked_walk(root, &mut files, &mut hashes)?;
        }
    }
    let worktrees = list_worktrees(root).unwrap_or_else(|err| {
        notes.push(err.message);
        Vec::new()
    });
    Ok(Baseline {
        schema: SCHEMA,
        captured_at: util::rfc3339_now(),
        mode: mode.to_string(),
        head,
        merge_base,
        base_ref: base_ref.map(str::to_string),
        branch_files,
        files,
        worktrees,
        hashes,
        preexisting_fingerprints: Vec::new(),
        notes,
    })
}

fn git_ok(root: &Path, args: &[&str]) -> Option<String> {
    util::git(root, args)
        .ok()
        .filter(|o| o.status == 0)
        .map(|o| o.stdout.trim().to_string())
}

fn split_z(text: &str) -> Vec<String> {
    text.split('\0')
        .filter(|s| !s.is_empty())
        .map(|s| s.replace('\\', "/"))
        .collect()
}

fn parse_porcelain(
    root: &Path,
    raw: &str,
    hashes: &mut BTreeMap<String, String>,
) -> Result<Vec<FileSnapshot>> {
    let parts: Vec<&str> = raw.split('\0').collect();
    let mut files = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        let entry = parts[i];
        if entry.len() < 3 {
            i += 1;
            continue;
        }
        let xy = entry.as_bytes();
        let path_in_entry = if entry.len() > 3 {
            entry[3..].trim_start_matches('"')
        } else {
            ""
        };
        let staged = xy[0];
        let unstaged = xy[1];
        let renamed = staged == b'R' || unstaged == b'R' || staged == b'C' || unstaged == b'C';
        let (path, previous) = if renamed {
            let next = parts.get(i + 1).copied().unwrap_or("");
            i += 2;
            (
                next.to_string(),
                Some(path_in_entry.trim_end_matches('"').to_string()),
            )
        } else {
            i += 1;
            (path_in_entry.trim_end_matches('"').to_string(), None)
        };
        if path.is_empty() {
            continue;
        }
        let rel = path.replace('\\', "/");
        let disposition = if renamed {
            FileDisposition::Renamed
        } else if staged == b'?' || unstaged == b'?' {
            FileDisposition::Untracked
        } else if staged == b'D' || unstaged == b'D' {
            FileDisposition::Deleted
        } else if staged != b' ' && staged != b'?' {
            FileDisposition::Staged
        } else {
            FileDisposition::Unstaged
        };
        let full = root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        let (worktree_hash, bytes) = if disposition != FileDisposition::Deleted
            && full.is_file()
            && !util::is_reparse_or_symlink(&full)
        {
            let data = fs::read(&full).unwrap_or_default();
            let len = data.len() as u64;
            let hash = sha256_hex(&data);
            hashes.insert(rel.clone(), hash.clone());
            (Some(hash), Some(len))
        } else {
            (None, None)
        };
        files.push(FileSnapshot {
            path: rel,
            previous_path: previous.map(|p| p.replace('\\', "/")),
            disposition,
            worktree_hash,
            index_hash: None,
            bytes,
        });
    }
    let _ = hashes;
    Ok(files)
}

fn hash_untracked_walk(
    root: &Path,
    files: &mut Vec<FileSnapshot>,
    hashes: &mut BTreeMap<String, String>,
) -> Result<()> {
    fn walk(
        root: &Path,
        dir: &Path,
        files: &mut Vec<FileSnapshot>,
        hashes: &mut BTreeMap<String, String>,
    ) -> Result<()> {
        for ent in fs::read_dir(dir)? {
            let ent = ent?;
            let path = ent.path();
            if util::is_reparse_or_symlink(&path) {
                continue;
            }
            let name = ent.file_name().to_string_lossy().to_string();
            if name == ".git" || name == "target" || name == ".slopgate" {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, files, hashes)?;
            } else if path.is_file() {
                let rel = util::relative_display(root, &path);
                let data = fs::read(&path).unwrap_or_default();
                let hash = sha256_hex(&data);
                hashes.insert(rel.clone(), hash.clone());
                files.push(FileSnapshot {
                    path: rel,
                    previous_path: None,
                    disposition: FileDisposition::Untracked,
                    worktree_hash: Some(hash),
                    index_hash: None,
                    bytes: Some(data.len() as u64),
                });
            }
        }
        Ok(())
    }
    walk(root, root, files, hashes)
}

fn list_worktrees(root: &Path) -> Result<Vec<WorktreeInfo>> {
    let out = util::git(root, &["worktree", "list", "--porcelain"])?;
    if out.status != 0 {
        return Err(SgError::unverified(
            "worktree",
            out.stderr.trim().to_string(),
        ));
    }
    let mut items = Vec::new();
    let mut current: Option<WorktreeInfo> = None;
    for line in out.stdout.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            if let Some(item) = current.take() {
                items.push(item);
            }
            current = Some(WorktreeInfo {
                path: path.to_string(),
                head: String::new(),
                branch: None,
            });
        } else if let Some(head) = line.strip_prefix("HEAD ") {
            if let Some(item) = current.as_mut() {
                item.head = head.to_string();
            }
        } else if let Some(branch) = line.strip_prefix("branch ") {
            if let Some(item) = current.as_mut() {
                item.branch = Some(branch.to_string());
            }
        }
    }
    if let Some(item) = current {
        items.push(item);
    }
    Ok(items)
}

pub fn task_paths(baseline: &Baseline) -> Vec<String> {
    if baseline.mode == "merge-base" && !baseline.branch_files.is_empty() {
        let mut paths = baseline.branch_files.clone();
        for file in &baseline.files {
            if !paths.iter().any(|p| p == &file.path) {
                paths.push(file.path.clone());
            }
        }
        paths
    } else {
        baseline.files.iter().map(|f| f.path.clone()).collect()
    }
}

pub fn preexisting_dirty(baseline: &Baseline, rel: &str) -> bool {
    baseline
        .files
        .iter()
        .any(|f| f.path == rel && f.disposition != FileDisposition::Clean)
}

pub fn store(root: &Path, baseline: &Baseline) -> Result<PathBuf> {
    let path = root.join(".slopgate").join("baseline.json");
    util::write_json(&path, baseline)?;
    Ok(path)
}

pub fn load(root: &Path) -> Result<Baseline> {
    let path = root.join(".slopgate").join("baseline.json");
    if !path.is_file() {
        return Err(SgError::unverified(
            "no_baseline",
            "begin_task has not captured a baseline",
        ));
    }
    let baseline: Baseline = util::read_json(&path)?;
    if baseline.schema != SCHEMA {
        return Err(SgError::fail(
            "baseline_schema",
            "unsupported baseline schema",
        ));
    }
    Ok(baseline)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_dirty_untracked_and_does_not_mutate() {
        let root = std::env::temp_dir().join(format!("sg-base-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        assert!(std::process::Command::new("git")
            .args(["init"])
            .current_dir(&root)
            .status()
            .unwrap()
            .success());
        fs::write(root.join("keep.txt"), b"one\n").unwrap();
        assert!(std::process::Command::new("git")
            .args([
                "-c",
                "user.email=slopgate@example.com",
                "-c",
                "user.name=SlopGate",
                "add",
                "keep.txt"
            ])
            .current_dir(&root)
            .status()
            .unwrap()
            .success());
        assert!(std::process::Command::new("git")
            .args([
                "-c",
                "user.email=slopgate@example.com",
                "-c",
                "user.name=SlopGate",
                "commit",
                "-m",
                "init"
            ])
            .current_dir(&root)
            .status()
            .unwrap()
            .success());
        fs::write(root.join("keep.txt"), b"two\n").unwrap();
        fs::write(root.join("new.txt"), b"fresh\n").unwrap();
        let before = fs::read(root.join("keep.txt")).unwrap();
        let baseline = capture(&root, "baseline", None).unwrap();
        assert!(baseline.files.iter().any(|f| f.path == "keep.txt"));
        assert!(baseline
            .files
            .iter()
            .any(|f| f.path == "new.txt" && f.worktree_hash.is_some()));
        assert_eq!(fs::read(root.join("keep.txt")).unwrap(), before);
        assert!(baseline.head.is_some());
        let _ = fs::remove_dir_all(&root);
    }
}
