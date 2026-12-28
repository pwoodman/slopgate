use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::util::{self, redact};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogMeta {
    pub schema: u32,
    pub id: String,
    pub command: Vec<String>,
    pub cwd: String,
    pub started_at: String,
    pub finished_at: String,
    pub exit: Option<i32>,
    pub timed_out: bool,
    pub truncated: bool,
    pub stdout_len: u64,
    pub stderr_len: u64,
    pub chunks: Vec<ChunkMeta>,
    pub isolation: String,
    #[serde(default)]
    pub duration_ms: u128,
    #[serde(default)]
    pub runner: String,
    #[serde(default)]
    pub env_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkMeta {
    pub seq: u64,
    pub stream: String,
    pub offset: u64,
    pub len: u64,
}

pub struct LogStore {
    dir: PathBuf,
}

impl LogStore {
    pub fn new(root: &Path) -> Result<Self> {
        let dir = util::resolve_inside(root, ".slopgate/logs")?;
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    pub fn create(&self, id: &str, command: &[String], cwd: &str) -> Result<LogWriter> {
        if id.is_empty()
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return Err(crate::error::SgError::fail(
                "log_id",
                "invalid log identifier",
            ));
        }
        let base = self.dir.join(id);
        fs::create_dir(&base)?;
        let stdout = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(base.join("stdout.bin"))?;
        let stderr = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(base.join("stderr.bin"))?;
        util::set_private_permissions(&base.join("stdout.bin"))?;
        util::set_private_permissions(&base.join("stderr.bin"))?;
        Ok(LogWriter {
            id: id.to_string(),
            command: command.to_vec(),
            cwd: cwd.to_string(),
            started_at: util::rfc3339_now(),
            stdout,
            stderr,
            stdout_len: 0,
            stderr_len: 0,
            chunks: Vec::new(),
            seq: 0,
            truncated: false,
            base,
            started: std::time::Instant::now(),
            environment_hash: String::new(),
        })
    }

    pub(crate) fn search(&self, id: &str, a: &serde_json::Value) -> Result<serde_json::Value> {
        use crate::SgError;
        use serde_json::json;
        let stream = a["stream"].as_str().unwrap_or("stdout");
        if a.get("byte_start").is_some()
            || a.get("start_line").is_some()
            || a["grep"].is_string() && a["contains"].is_string()
            || a["grep"].is_null() && a["contains"].is_null() && a["tail"].is_null()
        {
            return Err(SgError::fail(
                "args",
                "Use grep or contains with optional context, or tail. Omit offsets.",
            ));
        }
        let meta = self.read(id, None, None, Some(0), Some(1), stream)?;
        let re = a["grep"]
            .as_str()
            .map(|p| {
                regex::RegexBuilder::new(p)
                    .size_limit(256 * 1024)
                    .dfa_size_limit(512 * 1024)
                    .build()
            })
            .transpose()
            .map_err(|_| SgError::fail("args", "Invalid or too complex grep"))?;
        let literal = a["contains"].as_str().unwrap_or("");
        let radius = a["context"].as_u64().unwrap_or(0).min(10) as usize;
        let tail = a["tail"].as_u64();
        let count = tail
            .or_else(|| a["count"].as_u64())
            .unwrap_or(30)
            .clamp(1, 200) as usize;
        let f = fs::File::open(util::resolve_inside(
            &self.dir,
            &format!("{id}/{stream}.bin.safe"),
        )?)?;
        let mut before = std::collections::VecDeque::new();
        let mut rows = std::collections::VecDeque::new();
        let mut until = 0;
        for (i, line) in BufReader::new(f.take(64 * 1024 * 1024)).lines().enumerate() {
            let line = line?;
            let hit = re
                .as_ref()
                .map_or_else(|| line.contains(literal), |r| r.is_match(&line));
            let row = (i, crate::engine::clip(&line, 2048).to_owned());
            if hit {
                rows.append(&mut before);
                until = i + radius + 1;
            }
            if i < until {
                rows.push_back(row)
            } else {
                before.push_back(row);
                if before.len() > radius {
                    before.pop_front();
                }
            }
            if rows.len() >= count && tail.is_none() {
                rows.truncate(count);
                break;
            }
            while rows.len() > count {
                rows.pop_front();
            }
        }
        let mut budget = 4096usize;
        let mut output = vec![];
        if tail.is_some() {
            rows.make_contiguous().reverse()
        }
        for (i, line) in rows {
            if budget < 16 {
                break;
            }
            let s = format!("{}: {}", i + 1, crate::engine::clip(&line, budget - 12));
            budget = budget.saturating_sub(s.len() + 1);
            output.push(s);
        }
        if tail.is_some() {
            output.reverse()
        }
        Ok(
            json!({"log_id":id,"stream":stream,"lines":output,"count":output.len(),"truncated_log":meta["truncated_log"]}),
        )
    }
    pub fn read(
        &self,
        id: &str,
        start_line: Option<u64>,
        line_count: Option<u64>,
        byte_start: Option<u64>,
        byte_len: Option<u64>,
        stream: &str,
    ) -> Result<serde_json::Value> {
        if id.is_empty()
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return Err(crate::error::SgError::fail(
                "log_id",
                "invalid log identifier",
            ));
        }
        let meta: LogMeta = util::read_json(&util::resolve_inside(
            &self.dir,
            &format!("{id}/meta.json"),
        )?)?;
        let name = if stream == "stderr" {
            "stderr.bin"
        } else {
            "stdout.bin"
        };
        if meta.schema != 2 {
            return Err(crate::error::SgError::unverified(
                "legacy_log",
                "Rerun for a redacted log.",
            ));
        }
        let mut file = fs::File::open(util::resolve_inside(
            &self.dir,
            &format!("{id}/{name}.safe"),
        )?)?;
        if let Some(start) = byte_start {
            file.seek(SeekFrom::Start(start))?;
            let len = byte_len.unwrap_or(2048).min(8192) as usize;
            let mut buf = vec![0u8; len];
            let n = file.read(&mut buf)?;
            buf.truncate(n);
            let text = String::from_utf8_lossy(&buf);
            return Ok(serde_json::json!({
                "log_id": id,
                "stream": stream,
                "byte_start": start,
                "byte_len": n,
                "truncated_log": meta.truncated,
                "text": redact(&text),
                "raw_restricted": true,
            }));
        }
        let start = start_line.unwrap_or(0) as usize;
        let count = line_count.unwrap_or(30).clamp(1, 200) as usize;
        // Each little-endian checkpoint points to the start of a 64-line block in the redacted stream.
        let mut skip = start;
        let index_path = util::resolve_inside(&self.dir, &format!("{id}/{name}.idx"))?;
        if start >= 64 && index_path.is_file() {
            let mut index = fs::File::open(index_path)?;
            let checkpoint = (start / 64).min((index.metadata()?.len() / 8) as usize);
            if checkpoint > 0 {
                index.seek(SeekFrom::Start((checkpoint as u64 - 1) * 8))?;
                let mut offset = [0; 8];
                index.read_exact(&mut offset)?;
                file.seek(SeekFrom::Start(u64::from_le_bytes(offset)))?;
                skip -= checkpoint * 64;
            }
        }
        let mut lines = BufReader::new(file).lines().skip(skip).peekable();
        let mut slice = Vec::new();
        let mut remaining = 3500usize;
        let mut clipped = false;
        while slice.len() < count && remaining >= 128 {
            if lines
                .peek()
                .is_some_and(|v| v.as_ref().is_ok_and(|line| line.len() > remaining))
                && !slice.is_empty()
            {
                break;
            }
            let Some(line) = lines.next().transpose()? else {
                break;
            };
            let (preview, cut) = util::truncate_budget(&line, remaining / 4);
            clipped |= cut;
            remaining = remaining.saturating_sub(preview.len() + 1);
            slice.push(preview);
        }
        let omitted = meta.stdout_len.saturating_add(meta.stderr_len);
        Ok(serde_json::json!({
            "log_id": id,
            "stream": stream,
            "start_line": start,
            "count": slice.len(),
            "lines": slice,
            "truncated_log": meta.truncated,
            "stored_bytes": omitted,
            "next_line": lines.peek().is_some().then(||start + slice.len()),
            "line_clipped": clipped,
        }))
    }
}

pub fn verify_receipt(root: &Path, r: &crate::evidence::Receipt) -> bool {
    fn matches_log(root: &Path, id: &str, stream: &str, expected: &str) -> bool {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return false;
        }
        let filename = if stream == "cases" {
            "cases.json".to_string()
        } else {
            format!("{stream}.bin")
        };
        let Ok(path) = util::resolve_inside(root, &format!(".slopgate/logs/{id}/{filename}"))
        else {
            return false;
        };
        let Ok(mut f) = fs::File::open(path) else {
            return false;
        };
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        std::io::copy(&mut f, &mut hash).is_ok() && format!("{:x}", hash.finalize()) == expected
    }
    let Some(id) = r.log_id.as_deref() else {
        return false;
    };
    for (prefix, stream) in [("out:", "stdout"), ("err:", "stderr")] {
        let Some(digest) = r.inputs.iter().find_map(|s| s.strip_prefix(prefix)) else {
            return false;
        };
        if !matches_log(root, id, stream, digest) {
            return false;
        }
    }
    for hash in r.inputs.iter().filter_map(|s| s.strip_prefix("cases:")) {
        if !matches_log(root, id, "cases", hash) {
            return false;
        }
    }
    for red in r.inputs.iter().filter_map(|s| {
        s.strip_prefix("red_cases:")
            .or_else(|| s.strip_prefix("mutant_cases:"))
    }) {
        let Some((id, hash)) = red.split_once(':') else {
            return false;
        };
        if !matches_log(root, id, "cases", hash) {
            return false;
        }
    }
    for item in r.inputs.iter().filter_map(|s| {
        s.strip_prefix("red_out:")
            .or_else(|| s.strip_prefix("mutant_out:"))
    }) {
        let Some((id, hash)) = item.split_once(':') else {
            return false;
        };
        if !matches_log(root, id, "stdout", hash) {
            return false;
        }
    }
    for red in r.inputs.iter().filter_map(|s| {
        s.strip_prefix("red:")
            .or_else(|| s.strip_prefix("mutant_err:"))
    }) {
        let Some((id, hash)) = red.split_once(':') else {
            return false;
        };
        if !matches_log(root, id, "stderr", hash) {
            return false;
        }
    }
    true
}

pub struct LogWriter {
    id: String,
    command: Vec<String>,
    cwd: String,
    started_at: String,
    stdout: fs::File,
    stderr: fs::File,
    stdout_len: u64,
    stderr_len: u64,
    chunks: Vec<ChunkMeta>,
    seq: u64,
    truncated: bool,
    base: PathBuf,
    started: std::time::Instant,
    pub(crate) environment_hash: String,
}

impl LogWriter {
    pub fn mark_truncated(&mut self) {
        self.truncated = true;
    }
    pub fn write(&mut self, stream: &str, bytes: &[u8], quota: u64) -> Result<bool> {
        let used = if stream == "stderr" {
            self.stderr_len
        } else {
            self.stdout_len
        };
        if used >= quota {
            self.truncated = true;
            return Ok(false);
        }
        let room = (quota - used) as usize;
        let take = bytes.len().min(room);
        let file = if stream == "stderr" {
            &mut self.stderr
        } else {
            &mut self.stdout
        };
        file.write_all(&bytes[..take])?;
        if stream == "stderr" {
            self.stderr_len += take as u64;
        } else {
            self.stdout_len += take as u64;
        }
        self.chunks.push(ChunkMeta {
            seq: self.seq,
            stream: stream.to_string(),
            offset: used,
            len: take as u64,
        });
        self.seq += 1;
        if take < bytes.len() {
            self.truncated = true;
            let marker = b"\n[SLOPGATE_LOG_TRUNCATED]\n";
            let _ = file.write_all(marker);
            return Ok(false);
        }
        Ok(true)
    }

    pub fn preview(&self, stream: &str, max_chars: usize) -> Result<String> {
        let name = if stream == "stderr" {
            "stderr.bin"
        } else {
            "stdout.bin"
        };
        let bytes = fs::read(self.base.join(name)).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        let (body, _) = util::truncate_budget(&redact(&text), max_chars.div_ceil(4).max(1));
        Ok(redact(&body))
    }

    pub fn finish(
        mut self,
        exit: Option<i32>,
        timed_out: bool,
        isolation: &str,
    ) -> Result<LogMeta> {
        self.stdout.flush()?;
        self.stderr.flush()?;
        for name in ["stdout.bin", "stderr.bin"] {
            let raw = fs::read(self.base.join(name))?;
            let safe = redact(&String::from_utf8_lossy(&raw));
            let mut checkpoints = Vec::new();
            for (offset, _) in safe.match_indices('\n').skip(63).step_by(64) {
                checkpoints.extend_from_slice(&(offset as u64 + 1).to_le_bytes());
            }
            if !checkpoints.is_empty() {
                util::atomic_write(&self.base.join(format!("{name}.idx")), &checkpoints)?;
            }
            util::atomic_write(&self.base.join(format!("{name}.safe")), safe.as_bytes())?;
        }
        let meta = LogMeta {
            schema: 2,
            id: self.id.clone(),
            duration_ms: self.started.elapsed().as_millis(),
            env_hash: self.environment_hash,
            runner: crate::exec::binary(&self.command).into(),
            command: self.command,
            cwd: self.cwd,
            started_at: self.started_at,
            finished_at: util::rfc3339_now(),
            exit,
            timed_out,
            truncated: self.truncated,
            stdout_len: self.stdout_len,
            stderr_len: self.stderr_len,
            chunks: self.chunks,
            isolation: isolation.to_string(),
        };
        util::write_json(&self.base.join("meta.json"), &meta)?;
        util::set_private_permissions(&self.base.join("meta.json"))?;
        Ok(meta)
    }
}

pub(crate) fn collect(
    root: &Path,
    policy: &crate::policy::Policy,
    pins: &std::collections::BTreeSet<String>,
) -> Result<serde_json::Value> {
    let mut removed = [0usize; 2];
    for (kind, name) in ["logs", "originals"].iter().enumerate() {
        let dir = util::resolve_inside(root, &format!(".slopgate/{name}"))?;
        if !dir.is_dir() {
            continue;
        }
        let mut entries = vec![];
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            let id = entry.file_name().to_string_lossy().into_owned();
            let m = fs::symlink_metadata(&path)?;
            if util::is_link_metadata(&m) {
                continue;
            }
            let hex = |s: &str| s.bytes().all(|b| b.is_ascii_hexdigit());
            if kind == 0 {
                if !m.is_dir()
                    || !id
                        .strip_prefix("run-")
                        .is_some_and(|s| matches!(s.len(), 16 | 32) && hex(s))
                {
                    continue;
                }
                let Ok(meta) = util::resolve_inside(&dir, &format!("{id}/meta.json")) else {
                    continue;
                };
                if !util::read_json::<LogMeta>(&meta).is_ok_and(|v| v.id == id) {
                    continue;
                }
            } else if !m.is_file() || id.len() != 64 || !hex(&id) {
                continue;
            }
            entries.push((m.modified()?, id, m.len()));
        }
        entries.sort_unstable_by_key(|entry| std::cmp::Reverse(entry.0));
        let mut bytes = 0u64;
        for (rank, (time, id, size)) in entries.into_iter().enumerate() {
            bytes = bytes.saturating_add(size);
            if pins.contains(&id) {
                continue;
            }
            let expired = time
                .elapsed()
                .is_ok_and(|age| age.as_secs() > policy.max_age_days.saturating_mul(86400));
            if !expired
                && if kind == 0 {
                    rank < policy.max_logs
                } else {
                    bytes <= policy.max_originals_bytes
                }
            {
                continue;
            }
            let path = util::resolve_inside(&dir, &id)?;
            if kind == 0 {
                fs::remove_dir_all(path)?
            } else {
                fs::remove_file(path)?
            }
            removed[kind] += 1;
        }
    }
    Ok(serde_json::json!({"logs_removed":removed[0],"originals_removed":removed[1]}))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_marks_truncation_and_preview_redacts() {
        let root = std::env::temp_dir().join(format!("sg-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let store = LogStore::new(&root).unwrap();
        let mut writer = store
            .create("t1", &["echo".into()], &root.display().to_string())
            .unwrap();
        assert!(writer.write("stdout", b"hello ", 16).unwrap());
        assert!(!writer
            .write("stdout", b"AKIAIOSFODNN7EXAMPLE-overflow", 16)
            .unwrap());
        let preview = writer.preview("stdout", 400).unwrap();
        assert!(preview.contains("[SLOPGATE_LOG_TRUNCATED]") || preview.contains("hello"));
        assert!(!preview.contains("AKIAIOSFODNN7EXAMPLE"));
        let meta = writer.finish(Some(0), false, "test").unwrap();
        assert!(meta.truncated);
        let _ = fs::remove_dir_all(&root);
    }
}
