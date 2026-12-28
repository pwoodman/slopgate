use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::error::{Result, SgError};

pub(crate) fn unique_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|_| SgError::internal("entropy", "Could not generate unique identifier"))?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

const HEX: &[u8; 16] = b"0123456789abcdef";

pub fn hash_eq(left: &str, right: &str) -> bool {
    let a = left.trim().as_bytes();
    let b = right.trim().as_bytes();
    if a.len() != b.len() || a.len() != 64 {
        return false;
    }
    a.eq_ignore_ascii_case(b)
}

pub fn ct_eq(left: &str, right: &str) -> bool {
    let a = left.as_bytes();
    let b = right.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn rfc3339_now() -> String {
    let now = SystemTime::now();
    let nanos = now
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();
    format!("{}.{nanos:09}Z", rfc3339(now).trim_end_matches('Z'))
}

pub fn rfc3339(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86_400;
    let tod = secs % 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    let hour = tod / 3600;
    let min = (tod % 3600) / 60;
    let sec = tod % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}Z")
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = if month <= 2 { y + 1 } else { y };
    (year, month, day)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TokenEstimate {
    pub method: &'static str,
    pub tokens: usize,
    pub bytes: usize,
    pub chars: usize,
}

pub fn estimate_tokens(text: &str) -> TokenEstimate {
    let chars = text.chars().count();
    TokenEstimate {
        method: "chars/4",
        tokens: chars.div_ceil(4),
        bytes: text.len(),
        chars,
    }
}

pub fn truncate_budget(text: &str, max_tokens: usize) -> (String, bool) {
    let max = max_tokens.saturating_mul(4);
    if text.len() <= max {
        return (text.to_owned(), false);
    }
    let suffix = "...[truncated]";
    let mut end = max.saturating_sub(suffix.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    if max < suffix.len() {
        return (suffix[..max].to_owned(), true);
    }
    (format!("{}{suffix}", &text[..end]), true)
}

/// Redact secrets in agent-visible text. Raw logs stay intact.
pub fn redact(text: &str) -> String {
    static PATTERNS: std::sync::LazyLock<std::result::Result<Vec<regex::Regex>, regex::Error>> =
        std::sync::LazyLock::new(|| {
            [
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|\z)",
        r"\bAKIA[0-9A-Z]{16}\b",
        r"\bgh[pousr]_[A-Za-z0-9_]{20,}\b",
        r"\bgithub_pat_[A-Za-z0-9_]{20,}\b",
        r"\bsk-[A-Za-z0-9]{20,}\b",
        r"\bxox[baprs]-[A-Za-z0-9-]{10,}\b",
        r"(?i)\b(authorization)\s*[:=]\s*bearer\s+[A-Za-z0-9._\-~+/]+=*",
        r#"(?i)\b(api[_-]?key|secret|password|passwd|token|access[_-]?key)\b["']?\s*[:=]\s*(?:"[^"\n]*"|'[^'\n]*'|\S+)"#,
    ].iter().map(|p|regex::Regex::new(p)).collect()
        });
    let mut out = text.to_string();
    let Ok(patterns) = PATTERNS.as_ref() else {
        return "[REDACTED]".into();
    };
    for re in patterns {
        if let std::borrow::Cow::Owned(redacted) = re.replace_all(&out, "[REDACTED]") {
            out = redacted;
        }
    }
    out
}

pub fn read_bytes_limited(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if meta.len() > limit {
        return Err(SgError::fail(
            "file_too_large",
            format!("{} exceeds {limit} bytes", path.display()),
        ));
    }
    use std::io::Read;
    let mut result = Vec::with_capacity(meta.len().min(2 * 1024 * 1024) as usize);
    fs::File::open(path)?
        .take(limit.saturating_add(1))
        .read_to_end(&mut result)?;
    if result.len() as u64 > limit {
        return Err(SgError::fail("file_too_large", "File grew past read limit"));
    }
    Ok(result)
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    publish(path, bytes, true)
}

// Reconstructible, content-checked cache entries still need atomic visibility.
pub(crate) fn publish_cache(path: &Path, bytes: &[u8]) -> Result<()> {
    publish(path, bytes, false)
}

fn publish(path: &Path, bytes: &[u8], durable: bool) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    if durable {
        tmp.as_file().sync_all()?;
    }
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// Only for new files in a private disposable tree. The runner starts after
/// all file handles close. Never replace a file or follow a destination link.
pub(crate) fn write_trial_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(path)?;
    f.write_all(bytes)?;
    f.flush()?;
    Ok(())
}

pub fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<()> {
    let body = serde_json::to_vec_pretty(value)?;
    atomic_write(path, &body)
}

pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = fs::read(path)?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// Exclusive same-user lock. Hostile same-user writers can remove the file.
/// This is an OS advisory/exclusive lock, not a cross-user security boundary.
pub struct RepoLock {
    file: File,
    path: PathBuf,
}

impl RepoLock {
    pub fn acquire(root: &Path) -> Result<Self> {
        let dir = root.join(".slopgate");
        fs::create_dir_all(&dir)?;
        let path = dir.join("repo.lock");
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&path)?;
        lock_exclusive(&file)?;
        Ok(Self { file, path })
    }
}

impl Drop for RepoLock {
    fn drop(&mut self) {
        let _ = unlock(&self.file);
        let _ = &self.path;
    }
}

#[cfg(unix)]
fn lock_exclusive(file: &File) -> Result<()> {
    use std::os::unix::io::AsRawFd;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        return Err(SgError::fail("locked", "repository lock is held"));
    }
    Ok(())
}

#[cfg(unix)]
fn unlock(file: &File) -> Result<()> {
    use std::os::unix::io::AsRawFd;
    unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_UN) };
    Ok(())
}

#[cfg(windows)]
fn lock_exclusive(file: &File) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::TRUE;
    use windows_sys::Win32::Storage::FileSystem::{
        LockFileEx, LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY,
    };
    use windows_sys::Win32::System::IO::OVERLAPPED;
    let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        LockFileEx(
            file.as_raw_handle() as _,
            LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
            0,
            1,
            0,
            &mut overlapped,
        )
    };
    if ok != TRUE {
        return Err(SgError::fail("locked", "repository lock is held"));
    }
    Ok(())
}

#[cfg(windows)]
fn unlock(file: &File) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::UnlockFile;
    unsafe { UnlockFile(file.as_raw_handle() as _, 0, 0, 1, 0) };
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn lock_exclusive(_file: &File) -> Result<()> {
    Err(SgError::unverified(
        "lock_unsupported",
        "OS file locks are not implemented on this platform",
    ))
}

#[cfg(not(any(unix, windows)))]
fn unlock(_file: &File) -> Result<()> {
    Ok(())
}

pub fn is_reparse_or_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| is_link_metadata(&m))
}

pub fn is_link_metadata(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// Resolve `user_path` inside `root` without following symlinks or reparse points.
pub fn resolve_inside(root: &Path, user_path: &str) -> Result<PathBuf> {
    if user_path.contains('\0') {
        return Err(SgError::fail("path_rejected", "NUL in path"));
    }
    let root_canon = fs::canonicalize(root)
        .map_err(|_| SgError::fail("root_missing", "workspace root does not exist"))?;
    if is_reparse_or_symlink(root) {
        return Err(SgError::fail(
            "symlink_root",
            "workspace root is a reparse point",
        ));
    }
    let raw = Path::new(user_path);
    if raw.is_absolute() {
        return Err(SgError::fail(
            "path_rejected",
            "absolute paths are not accepted; pass a workspace-relative path",
        ));
    }
    let mut acc = root_canon.clone();
    for component in raw.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(SgError::fail("path_escape", "parent traversal is rejected"));
            }
            Component::Normal(part) => {
                let part_str = part.to_string_lossy();
                if part_str == ".." || part_str.contains(['/', '\\']) {
                    return Err(SgError::fail("path_escape", "invalid path component"));
                }
                #[cfg(windows)]
                {
                    let stem = part_str
                        .split('.')
                        .next()
                        .unwrap_or_default()
                        .trim_end()
                        .to_ascii_uppercase();
                    let device = matches!(
                        stem.as_str(),
                        "NUL" | "CON" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
                    ) || (stem.starts_with("COM") || stem.starts_with("LPT"))
                        && stem.len() == 4
                        && stem.as_bytes()[3].is_ascii_digit();
                    if device || part_str.ends_with(['.', ' ']) || part_str.contains(':') {
                        return Err(SgError::fail("path_escape","Device paths, alternate streams and ambiguous Windows names are rejected."));
                    }
                }
                acc.push(part);
                if is_reparse_or_symlink(&acc) {
                    return Err(SgError::fail(
                        "symlink_escape",
                        format!("refusing reparse point {}", acc.display()),
                    ));
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(SgError::fail(
                    "path_escape",
                    "path escapes the workspace root",
                ));
            }
        }
    }
    if !path_within(&root_canon, &acc) {
        return Err(SgError::fail(
            "path_escape",
            "resolved path is outside the workspace root",
        ));
    }
    Ok(acc)
}

pub fn path_within(root: &Path, candidate: &Path) -> bool {
    let root_n = normalize_key(root);
    let cand_n = normalize_key(candidate);
    if cand_n == root_n {
        return true;
    }
    let prefix = if root_n.ends_with(std::path::MAIN_SEPARATOR) {
        root_n
    } else {
        format!("{root_n}{}", std::path::MAIN_SEPARATOR)
    };
    cand_n.starts_with(&prefix)
}

fn normalize_key(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\");
    let stripped = text.trim_start_matches(r"\\?\");
    #[cfg(windows)]
    {
        stripped.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        stripped.replace('\\', "/")
    }
}

pub fn relative_display(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

pub fn looks_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8192).any(|b| *b == 0)
}

pub struct GitOutput {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

const GIT_DENY: &[&str] = &[
    "reset",
    "clean",
    "checkout",
    "restore",
    "switch",
    "rebase",
    "merge",
    "commit",
    "push",
    "pull",
    "stash",
    "am",
    "cherry-pick",
    "revert",
    "filter-branch",
    "gc",
    "prune",
    "update-ref",
    "branch",
    "tag",
    "remote",
    "submodule",
    "config",
    "init",
    "clone",
    "fetch",
    "add",
    "rm",
    "mv",
];

pub fn git(root: &Path, args: &[&str]) -> Result<GitOutput> {
    if args.is_empty() {
        return Err(SgError::internal("git_args", "empty git invocation"));
    }
    let sub = args
        .iter()
        .find(|a| !a.starts_with('-'))
        .copied()
        .unwrap_or(args[0]);
    if GIT_DENY.contains(&sub) {
        return Err(SgError::fail(
            "git_denied",
            format!("destructive or mutating git command refused: {sub}"),
        ));
    }
    let git = which_from_path(if cfg!(windows) { "git.exe" } else { "git" })
        .ok_or_else(|| SgError::unverified("git_missing", "Git is missing from PATH"))?;
    if path_within(&fs::canonicalize(root)?, &fs::canonicalize(&git)?) {
        return Err(SgError::unverified(
            "git_path",
            "Refusing Git inside the workspace",
        ));
    }
    let output = std::process::Command::new(git)
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
        ])
        .args(args)
        .current_dir(root)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .map_err(|err| SgError::unverified("git_missing", format!("git is not runnable: {err}")))?;
    Ok(GitOutput {
        status: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

pub fn which_from_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".into())
            .split(';')
            .map(|s| s.to_string())
            .collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&path_var) {
        if !dir.is_absolute() {
            continue;
        }
        for ext in &exts {
            let candidate = if ext.is_empty()
                || name
                    .to_ascii_lowercase()
                    .ends_with(&ext.to_ascii_lowercase())
            {
                dir.join(name)
            } else {
                dir.join(format!("{name}{ext}"))
            };
            if candidate.is_file() && (!cfg!(windows) || !is_reparse_or_symlink(&candidate)) {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn set_private_permissions(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(path)?.permissions();
        perms.set_mode(0o600);
        fs::set_permissions(path, perms)?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

pub fn newline_style(bytes: &[u8]) -> &'static str {
    let crlf = bytes.windows(2).filter(|w| *w == b"\r\n").count();
    let lf = bytes.iter().filter(|b| **b == b'\n').count();
    if crlf == 0 && lf == 0 {
        "none"
    } else if crlf == lf {
        "crlf"
    } else if crlf == 0 {
        "lf"
    } else {
        "mixed"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable_and_compare_is_exact() {
        assert_eq!(sha256_hex(b"abc").len(), 64);
        assert!(ct_eq("ab", "ab"));
        assert!(!ct_eq("ab", "ac"));
        assert!(!ct_eq("ab", "abc"));
    }

    #[test]
    fn redacts_aws_and_bearer() {
        let text = "key AKIAIOSFODNN7EXAMPLE and Authorization: Bearer supersecretvalue";
        let out = redact(text);
        assert!(!out.contains("AKIAIOSFODNN7EXAMPLE"));
        assert!(!out.contains("supersecretvalue"));
        assert!(out.contains("[REDACTED]"));
    }

    #[test]
    fn rejects_parent_escape() {
        let tmp = std::env::temp_dir().join(format!("sg-path-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("sub")).unwrap();
        let err = resolve_inside(&tmp, "../secret").unwrap_err();
        assert_eq!(err.code, "path_escape");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn token_estimate_is_labeled() {
        let est = estimate_tokens("abcd");
        assert_eq!(est.method, "chars/4");
        assert_eq!(est.tokens, 1);
    }
}
