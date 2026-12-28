use std::fs;
use std::io::Write;
use std::path::Path;

use serde::Serialize;
use serde_json::{json, Value};

use crate::error::{Result, SgError};
use crate::util::{self, hash_eq, sha256_hex};

#[derive(Debug, Clone, Serialize)]
pub struct PatchReport {
    pub path: String,
    pub before_hash: String,
    pub after_hash: String,
    pub newline: &'static str,
    pub bytes: usize,
    pub rolled_back: bool,
}

/// Exact unique replacement. Bytes, permissions, and newline style are preserved
/// because the edit is a byte substitution plus an atomic same-directory rename.
pub fn patch_exact(
    root: &Path,
    rel: &str,
    search: &str,
    replace: &str,
    expected_hash: &str,
) -> Result<PatchReport> {
    let staged = stage(root, rel, search, replace, expected_hash)?;
    staged.commit(root)
}

#[derive(serde::Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub path: String,
    pub search: String,
    pub replace: String,
    pub expected_hash: String,
}

struct Stage {
    tmp: tempfile::NamedTempFile,
    original: Vec<u8>,
    report: PatchReport,
}
impl Stage {
    fn commit(self, root: &Path) -> Result<PatchReport> {
        let path = util::resolve_inside(root, &self.report.path)?;
        if sha256_hex(&fs::read(&path)?) != self.report.before_hash {
            return Err(SgError::fail(
                "concurrent_edit",
                "file changed while the patch was being prepared",
            ));
        }
        self.tmp.persist(&path).map_err(|e| e.error)?;
        Ok(self.report)
    }
}

fn stage(
    root: &Path,
    rel: &str,
    search: &str,
    replace: &str,
    expected_hash: &str,
) -> Result<Stage> {
    stage_inner(
        root,
        rel,
        search,
        replace,
        expected_hash,
        Operation::Replace,
    )
}
pub(crate) fn append(
    root: &Path,
    rel: &str,
    text: &str,
    expected_hash: &str,
) -> Result<PatchReport> {
    stage_inner(root, rel, "", text, expected_hash, Operation::Append)?.commit(root)
}

enum Operation {
    Replace,
    Append,
    Restore,
}

fn stage_inner(
    root: &Path,
    rel: &str,
    search: &str,
    replace: &str,
    expected_hash: &str,
    op: Operation,
) -> Result<Stage> {
    let restore = matches!(op, Operation::Restore);
    let append = matches!(op, Operation::Append);
    if append && replace.is_empty() {
        return Err(SgError::fail(
            "empty_append",
            "Supply nonempty text to append.",
        ));
    }
    if rel.replace('\\', "/").split('/').any(|p| {
        p.is_empty()
            || p == "."
            || p.contains(':')
            || matches!(
                p.trim_end_matches(['.', ' ']).to_ascii_lowercase().as_str(),
                ".slopgate" | ".git"
            )
    }) {
        return Err(SgError::fail(
            "protected_path",
            "Use a normalized source path outside repository and gate metadata.",
        ));
    }
    if search.is_empty() && !restore && !append {
        return Err(SgError::fail(
            "empty_search",
            "search text must be non-empty",
        ));
    }
    let limit = crate::policy::Policy::load(root)?.0.max_file_bytes;
    if !restore && search.len().max(replace.len()) as u64 > limit {
        return Err(SgError::fail(
            "patch_limit",
            "search or replace exceeds policy.max_file_bytes",
        ));
    }
    let path = util::resolve_inside(root, rel)?;
    if !path.is_file() {
        return Err(SgError::fail(
            "missing_file",
            "patch target does not exist or is not a file",
        ));
    }
    if util::is_reparse_or_symlink(&path) {
        return Err(SgError::fail(
            "symlink_escape",
            "refusing to patch a symlink or reparse point",
        ));
    }
    let meta = fs::symlink_metadata(&path)?;
    if meta.permissions().readonly() {
        return Err(SgError::fail(
            "readonly",
            "refusing to change a read-only file",
        ));
    }
    let original = util::read_bytes_limited(&path, limit)?;
    if std::str::from_utf8(&original).is_err() || original.contains(&0) {
        return Err(SgError::fail(
            "patch_encoding",
            "only UTF-8 text files may be patched",
        ));
    }
    let before = sha256_hex(&original);
    if !hash_eq(&before, expected_hash) {
        return Err(SgError::fail(
            "hash_conflict",
            format!(
                "file bytes do not match expected_hash. current_hash is {before}. Inspect the changed file before retrying."
            ),
        ));
    }
    // Inspect emits LF-delimited lines. Only translate pure LF input for
    // uniform CRLF files. Journal restores always use the original bytes.
    let crlf = !restore
        && (search.contains('\n') || replace.contains('\n'))
        && util::newline_style(&original) == "crlf";
    let convert =
        |s: &str| (crlf && s.contains('\n') && !s.contains('\r')).then(|| s.replace('\n', "\r\n"));
    let normalized_search = convert(search);
    let normalized_replace = convert(replace);
    let needle = normalized_search.as_deref().unwrap_or(search).as_bytes();
    let replace = normalized_replace.as_deref().unwrap_or(replace);
    let hits = if append {
        vec![original.len()]
    } else if restore && original == needle {
        vec![0]
    } else {
        find_all(&original, needle)
    };
    if hits.is_empty() {
        return Err(SgError::fail(
            "no_match",
            "verbatim search text was not found",
        ));
    }
    if hits.len() != 1 {
        return Err(SgError::fail(
            "ambiguous_match",
            format!("search matched {} times; need exactly one", hits.len()),
        ));
    }
    let at = hits[0];
    let mut next = Vec::with_capacity(original.len() - needle.len() + replace.len());
    next.extend_from_slice(&original[..at]);
    next.extend_from_slice(replace.as_bytes());
    next.extend_from_slice(&original[at + needle.len()..]);
    if !restore && next == original {
        return Err(SgError::fail("no_change","Replacement leaves the file unchanged. Check the failing behavior before submitting different code."));
    }

    if next.len() as u64 > limit {
        return Err(SgError::fail(
            "patch_limit",
            "Result exceeds policy.max_file_bytes",
        ));
    }
    let parent = path
        .parent()
        .ok_or_else(|| SgError::internal("patch_parent", "file has no parent"))?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(&next)?;
    tmp.as_file().set_permissions(meta.permissions())?;
    tmp.as_file().sync_all()?;
    let report = PatchReport {
        path: rel.replace('\\', "/"),
        before_hash: before,
        after_hash: sha256_hex(&next),
        newline: util::newline_style(&original),
        bytes: next.len(),
        rolled_back: false,
    };
    Ok(Stage {
        tmp,
        original,
        report,
    })
}

#[derive(Serialize, serde::Deserialize)]
struct Backup {
    path: String,
    before: String,
    after: String,
    text: String,
}

fn restore(root: &Path, backups: &[Backup]) -> Result<()> {
    let mut pending = vec![];
    for b in backups {
        let path = util::resolve_inside(root, &b.path)?;
        let current =
            util::read_bytes_limited(&path, crate::policy::Policy::load(root)?.0.max_file_bytes)?;
        let hash = sha256_hex(&current);
        if hash == b.before {
            continue;
        }
        if hash != b.after || sha256_hex(b.text.as_bytes()) != b.before {
            return Err(SgError::fail(
                "batch_conflict",
                format!(
                    "{} changed. Preserved the batch journal for review.",
                    b.path
                ),
            ));
        }
        let text = std::str::from_utf8(&current)
            .map_err(|_| SgError::fail("patch_encoding", "expected UTF-8"))?;
        pending.push(stage_restore(root, b, text)?);
    }
    for change in pending {
        change.commit(root)?;
    }
    Ok(())
}

fn stage_restore(root: &Path, b: &Backup, current: &str) -> Result<Stage> {
    stage_inner(
        root,
        &b.path,
        current,
        &b.text,
        &b.after,
        Operation::Restore,
    )
}

pub fn recover(root: &Path, expected: &str) -> Result<Vec<String>> {
    let journal = util::resolve_inside(root, ".slopgate/batch.json")?;
    let data = util::read_bytes_limited(&journal, 64 * 1024 * 1024)?;
    if sha256_hex(&data) != expected {
        return Err(SgError::fail(
            "batch_hash",
            "Review the journal first and supply its SHA-256.",
        ));
    }
    if data.first() == Some(&b'{') {
        let journal_data: Transaction = serde_json::from_slice(&data)?;
        let limit = crate::policy::Policy::load(root)?.0.max_file_bytes;
        rollback(root, &journal_data.changes, limit)?;
        fs::remove_file(journal)?;
        return Ok(journal_data.changes.into_iter().map(|c| c.path).collect());
    }
    let backups: Vec<Backup> = serde_json::from_slice(&data)?;
    restore(root, &backups)?;
    fs::remove_file(journal)?;
    Ok(backups.into_iter().map(|b| b.path).collect())
}

pub fn batch(root: &Path, edits: &[Edit]) -> Result<Vec<PatchReport>> {
    if !(1..=12).contains(&edits.len()) {
        return Err(SgError::fail("batch_size", "Expected 1 to 12 edits."));
    }
    let mut stages = vec![];
    let mut seen = std::collections::BTreeSet::new();
    let mut backups = vec![];
    let journal = util::resolve_inside(root, ".slopgate/batch.json")?;
    if journal.try_exists()? {
        return Err(SgError::fail(
            "batch_pending",
            "Review and recover the interrupted batch first.",
        ));
    }
    for e in edits {
        let key = fs::canonicalize(util::resolve_inside(root, &e.path)?)?
            .to_string_lossy()
            .to_lowercase();
        if !seen.insert(key) {
            return Err(SgError::fail(
                "overlap",
                "Combine replacements in the same file into one unique span.",
            ));
        }
        let stage = stage(root, &e.path, &e.search, &e.replace, &e.expected_hash)?;
        backups.push(Backup {
            path: e.path.clone(),
            before: stage.report.before_hash.clone(),
            after: stage.report.after_hash.clone(),
            text: String::from_utf8(stage.original.clone())
                .map_err(|_| SgError::fail("patch_encoding", "expected UTF-8"))?,
        });
        stages.push(stage);
    }
    let data = serde_json::to_vec(&backups)?;
    if data.len() > 64 * 1024 * 1024 {
        return Err(SgError::fail("batch_limit", "Batch exceeds journal limit."));
    }
    util::atomic_write(&journal, &data)?;
    let mut reports = vec![];
    for change in stages {
        match change.commit(root) {
            Ok(r) => reports.push(r),
            Err(err) => {
                restore(root, &backups[..reports.len()])?;
                fs::remove_file(&journal)?;
                return Err(err);
            }
        }
    }
    fs::remove_file(journal)?;
    Ok(reports)
}

fn find_all(hay: &[u8], needle: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    if needle.is_empty() || hay.len() < needle.len() {
        return out;
    }
    let finder = memchr::memmem::Finder::new(needle);
    if let Some(first) = finder.find(hay) {
        out.push(first);
        // A second occurrence can start inside the first one.
        if let Some(second) = finder.find(&hay[first + 1..]) {
            out.push(first + 1 + second);
        }
    }
    out
}

pub(crate) fn extend_schema(s: &mut Value) {
    let p = &mut s["properties"];
    p["scoped"] = json!({
        "type":"object","additionalProperties":false,"required":["edits","invariants_to_preserve"],
        "description":"Python only. Use inspect full=true body_ranges. Batch disjoint line replacements. Limit 30 removed plus supplied lines.",
        "properties":{
            "stage":{"type":"object","additionalProperties":false,"required":["argv","inputs","require_isolation"],
                "description":"Run an externally approved Python suite in project copies. Only write a reproduced complete pass.",
                "properties":{
                    "argv":{"type":"array","minItems":1,"maxItems":64,"items":{"type":"string","minLength":1}},
                    "require_isolation":{"type":"boolean"},
                    "inputs":{"type":"array","minItems":1,"maxItems":6,"items":{
                        "type":"object","additionalProperties":false,"required":["path","hash"],
                        "properties":{"path":{"type":"string","minLength":1},"hash":{"type":"string","minLength":64,"maxLength":64}}
                    }}
                }},
            "invariants_to_preserve":{"type":"array","minItems":1,"maxItems":6,"items":{"type":"string","minLength":4,"maxLength":200}},
            "refactor_reason":{"type":"string","minLength":12,"maxLength":320,"description":"Justify a larger edit or a whole multiline suite. Absolute limit 120 lines."},
            "edits":{"type":"array","minItems":1,"maxItems":12,"items":{
                "type":"object","additionalProperties":false,"required":["line","body"],
                "properties":{
                    "symbol":{"type":"string","minLength":1,"maxLength":512,"description":"Optional for a unique body range. Supply the qualified name for nested functions."},
                    "line":{"type":"integer","minimum":1},
                    "end":{"type":"integer","minimum":1,"description":"Last original line, inclusive."},
                    "body":{"type":"string","minLength":1,"maxLength":8192,"description":"Replacement with first line indentation implicit."}
                }
            }}
        }
    });
    p["operation"] = json!({"type":"string","enum":["replace","create","delete","rename"]});
    p["content"] = json!({"type":"string","description":"New file text for operation=create (path must be absent)"});
    p["to"] = json!({"type":"string","minLength":1,"description":"Absent destination of operation=rename"});
    p["hunks"] = json!({"type":"array","minItems":1,"maxItems":64,"items":{"type":"object","additionalProperties":false,"required":["search","replace"],"properties":{"search":{"type":"string","minLength":1},"replace":{"type":"string"}}}});
    p["dry_run"] = json!({"type":"boolean","description":"Preview unified diff and syntax risks without applying changes"});
    let mut fields = json!({});
    for k in [
        "path",
        "search",
        "replace",
        "symbol",
        "expected_hash",
        "hunks",
        "operation",
        "content",
        "to",
        "append",
    ] {
        fields[k] = p[k].clone();
    }
    p["also"]["items"] = json!({"type":"object","required":["path"],"properties":fields,"additionalProperties":false});
    p["expected_hash"]["description"] =
        json!("Required current version from inspect. For operation=create only, use absent.");
    p["also"]["items"]["properties"]["expected_hash"] = p["expected_hash"].clone();
    s["required"] = json!(["path"]);
}
#[derive(Serialize, serde::Deserialize)]
struct Transaction {
    changes: Vec<Change>,
}
#[derive(Serialize, serde::Deserialize)]
struct Change {
    path: String,
    old: Option<String>,
    after: Option<String>,
    mode: Option<u32>,
}
fn invalid(msg: &str) -> SgError {
    SgError::fail("args", msg)
}
fn source_path(root: &Path, p: &str) -> Result<std::path::PathBuf> {
    if p.split('/').any(|c| {
        matches!(
            c.to_ascii_lowercase().as_str(),
            "" | "." | ".." | ".git" | ".slopgate"
        ) || c.contains(['\\', ':'])
            || c.ends_with(['.', ' '])
    }) {
        return Err(invalid("Expected normalized project path"));
    }
    util::resolve_inside(root, p)
}
fn current(root: &Path, p: &str, limit: u64) -> Result<Option<String>> {
    let f = source_path(root, p)?;
    if !f.try_exists()? {
        return Ok(None);
    }
    let meta = f.metadata()?;
    if !meta.is_file() || meta.permissions().readonly() {
        return Err(SgError::fail("readonly", "Expected writable file"));
    }
    let b = util::read_bytes_limited(&f, limit)?;
    if b.contains(&0) {
        return Err(invalid("Binary file"));
    }
    Ok(Some(
        String::from_utf8(b).map_err(|_| invalid("Expected UTF-8 file"))?,
    ))
}
fn digest(s: Option<&str>) -> Option<String> {
    s.map(|s| sha256_hex(s.as_bytes()))
}
fn install(
    root: &Path,
    c: &Change,
    expected: Option<&str>,
    new: Option<&str>,
    limit: u64,
) -> Result<()> {
    let path = source_path(root, &c.path)?;
    let check = || -> Result<()> {
        if digest(current(root, &c.path, limit)?.as_deref()).as_deref() != expected {
            return Err(SgError::fail(
                "concurrent_edit",
                format!("{} changed during transaction", c.path),
            ));
        }
        Ok(())
    };
    check()?;
    if let Some(text) = new {
        let parent = path.parent().ok_or_else(|| invalid("No parent"))?;
        fs::create_dir_all(parent)?;
        source_path(root, &c.path)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(text.as_bytes())?;
        #[cfg(unix)]
        if let Some(mode) = c.mode {
            use std::os::unix::fs::PermissionsExt;
            tmp.as_file()
                .set_permissions(fs::Permissions::from_mode(mode & 0o777))?;
        }
        tmp.as_file().sync_all()?;
        check()?;
        if expected.is_some() {
            tmp.persist(path).map_err(|e| e.error)?;
        } else {
            tmp.persist_noclobber(path).map_err(|e| e.error)?;
        }
    } else if expected.is_some() {
        fs::remove_file(path)?;
    }
    Ok(())
}
fn rollback(root: &Path, changes: &[Change], limit: u64) -> Result<()> {
    for c in changes.iter().rev() {
        let now = current(root, &c.path, limit)?;
        if now == c.old {
            continue;
        }
        install(root, c, c.after.as_deref(), c.old.as_deref(), limit)?;
    }
    Ok(())
}
fn hunks(old: &str, edits: &[Value]) -> Result<String> {
    let crlf = util::newline_style(old.as_bytes()) == "crlf";
    let norm = |s: &str| {
        if crlf && !s.contains('\r') {
            s.replace('\n', "\r\n")
        } else {
            s.to_owned()
        }
    };
    let mut spans = vec![];
    for e in edits {
        let needle = norm(field(e, "search")?);
        let hits = find_all(old.as_bytes(), needle.as_bytes());
        let [at] = hits.as_slice() else {
            return Err(SgError::fail(
                if hits.is_empty() {
                    "no_match"
                } else {
                    "ambiguous_match"
                },
                "Each hunk needs a unique nonempty search in the original file",
            ));
        };
        spans.push((*at, *at + needle.len(), norm(field(e, "replace")?)));
    }
    spans.sort_unstable();
    let mut result = old.to_owned();
    let mut end = old.len();
    for (i, j, text) in spans.into_iter().rev() {
        if j > end {
            return Err(SgError::fail("overlap", "Hunks overlap"));
        }
        result.replace_range(i..j, &text);
        end = i;
    }
    Ok(result)
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .ok_or_else(|| invalid(&format!("Missing {k}")))
}
pub(crate) fn transaction(
    root: &Path,
    args: &Value,
    limit: u64,
    authorize: impl Fn(&str, Option<&str>) -> Result<()>,
    save: impl FnOnce(&[(String, Option<String>)]) -> Result<()>,
) -> Result<Value> {
    let journal = util::resolve_inside(root, ".slopgate/batch.json")?;
    if journal.try_exists()? {
        return Err(SgError::fail(
            "batch_pending",
            "Recover pending edits first",
        ));
    }
    let mut changes = vec![];
    let mut desired = vec![];
    let mut seen = std::collections::BTreeSet::new();
    let mut reports = vec![];
    let dry = args["dry_run"] == true;
    let mut remaining = 8192usize;
    for e in std::iter::once(args).chain(args["also"].as_array().into_iter().flatten()) {
        let path = field(e, "path")?.replace('\\', "/");
        let op = e["operation"].as_str().unwrap_or("replace");
        let expected = e["expected_hash"]
            .as_str()
            .filter(|v| !(op == "create" && *v == "absent"));
        if e.get("symbol").is_some()
            || e.get("replace_path").is_some()
            || e.get("allow_preexisting").is_some()
        {
            return Err(invalid(
                "Transactional edits require inline text and guarded hashes",
            ));
        }
        if op != "create" && expected.is_none() {
            return Err(invalid("Missing expected_hash"));
        }
        authorize(&path, expected)?;
        let old = current(root, &path, limit)?;
        if digest(old.as_deref()).as_deref() != expected || op == "create" && expected.is_some() {
            return Err(SgError::fail(
                "hash_conflict",
                "Expected matching hash or absent create target",
            ));
        }
        #[cfg(unix)]
        let mode = if old.is_some() {
            use std::os::unix::fs::PermissionsExt;
            Some(source_path(root, &path)?.metadata()?.permissions().mode())
        } else {
            None
        };
        #[cfg(not(unix))]
        let mode = None;
        let mut planned = vec![];
        let keys = |allowed: &[&str]| -> Result<()> {
            if ["content", "to", "append", "hunks", "search", "replace"]
                .iter()
                .any(|k| e.get(*k).is_some() && !allowed.contains(k))
            {
                return Err(invalid("Conflicting edit modes"));
            }
            Ok(())
        };
        let next = match op {
            "create" => {
                keys(&["content"])?;
                Some(field(e, "content")?.to_owned())
            }
            "delete" => {
                keys(&[])?;
                None
            }
            "rename" => {
                keys(&["to"])?;
                let to = field(e, "to")?.replace('\\', "/");
                authorize(&to, None)?;
                if current(root, &to, limit)?.is_some() {
                    return Err(SgError::fail("hash_conflict", "Destination already exists"));
                }
                planned.push((to, None, old.clone()));
                None
            }
            "replace" => {
                let src = old.as_deref().ok_or_else(|| invalid("Missing target"))?;
                Some(if let Some(a) = e["hunks"].as_array() {
                    keys(&["hunks"])?;
                    hunks(src, a)?
                } else if let Some(a) = e["append"].as_str() {
                    keys(&["append"])?;
                    format!("{src}{a}")
                } else {
                    keys(&["search", "replace"])?;
                    hunks(src, std::slice::from_ref(e))?
                })
            }
            _ => return Err(invalid("Invalid operation")),
        };
        if old == next {
            return Err(SgError::fail(
                "no_change",
                "No change for this path. Remove the redundant edit.",
            ));
        }
        planned.push((path, old, next));
        for (path, old, next) in planned {
            if !seen.insert(path.to_lowercase()) {
                return Err(invalid("Use hunks for multiple changes in one file"));
            }
            if next.as_ref().is_some_and(|n| n.len() as u64 > limit) {
                return Err(invalid("Result exceeds policy.max_file_bytes"));
            }
            let after = digest(next.as_deref());
            let mut report = json!({"path":path,"operation":op,"before_hash":digest(old.as_deref()),"after_hash":after});
            if dry {
                let a = old.as_deref().unwrap_or("");
                let b = next.as_deref().unwrap_or("");
                let diff = similar::TextDiff::configure()
                    .timeout(std::time::Duration::from_millis(250))
                    .diff_lines(a, b)
                    .unified_diff()
                    .header(
                        if old.is_none() { "/dev/null" } else { &path },
                        if next.is_none() { "/dev/null" } else { &path },
                    )
                    .to_string();
                let preview = crate::engine::clip(&diff, remaining);
                remaining = remaining.saturating_sub(preview.len());
                report["diff"] = json!(util::redact(preview));
                report["truncated"] = json!(preview.len() < diff.len());
                let file = Path::new(&path);
                let parsed = next.as_ref().and_then(|src| {
                    crate::grammar::analyze(file, crate::parse::detect(file, src), src)
                });
                report["syntax"] =
                    json!(parsed.map(|p| json!({"complete":p.complete,"issues":p.issue_count})));
                report["risk"] = json!(if next.is_none() {
                    "removal: check dependents"
                } else if ["panic!", "throw ", "raise ", "return err"]
                    .iter()
                    .any(|k| b.matches(k).count() != a.matches(k).count())
                {
                    "error paths changed"
                } else {
                    "review changed behavior"
                });
            }
            reports.push(report);
            changes.push(Change {
                path,
                old,
                after,
                mode,
            });
            desired.push(next);
        }
    }
    if dry {
        return Ok(json!({"dry_run":true,"changes":reports}));
    }
    let tx = Transaction { changes };
    let bytes = serde_json::to_vec(&tx)?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err(invalid("Journal size exceeded"));
    }
    util::atomic_write(&journal, &bytes)?;
    let mut committed = 0;
    let applied = (|| -> Result<()> {
        for (c, n) in tx.changes.iter().zip(desired.iter()) {
            install(
                root,
                c,
                digest(c.old.as_deref()).as_deref(),
                n.as_deref(),
                limit,
            )?;
            committed += 1;
        }
        save(
            &tx.changes
                .iter()
                .map(|c| (c.path.clone(), c.after.clone()))
                .collect::<Vec<_>>(),
        )
    })();
    if let Err(e) = applied {
        rollback(root, &tx.changes[..committed], limit)?;
        fs::remove_file(journal)?;
        return Err(e);
    }
    fs::remove_file(journal)?;
    let mut report = reports.remove(0);
    report["also"] = json!(reports);
    Ok(report)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn scratch() -> std::path::PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "sg-patch-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn unique_match_preserves_crlf_and_rejects_stale_hash() {
        let root = scratch();
        fs::write(root.join("a.txt"), b"alpha\r\nbeta\r\nbeta\r\n").unwrap();
        let hash = sha256_hex(&fs::read(root.join("a.txt")).unwrap());
        let err = patch_exact(&root, "a.txt", "beta", "gamma", &hash).unwrap_err();
        assert_eq!(err.code, "ambiguous_match");
        let report = patch_exact(&root, "a.txt", "alpha", "ALPHA", &hash).unwrap();
        let bytes = fs::read(root.join("a.txt")).unwrap();
        assert_eq!(bytes, b"ALPHA\r\nbeta\r\nbeta\r\n");
        assert_eq!(report.newline, "crlf");
        let err = patch_exact(&root, "a.txt", "ALPHA", "x", &hash).unwrap_err();
        assert_eq!(err.code, "hash_conflict");
        assert!(err.message.contains(&sha256_hex(&bytes)));
        let upper = sha256_hex(&bytes).to_ascii_uppercase();
        patch_exact(&root, "a.txt", "ALPHA", "x", &upper).unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn multiline_preserves_bom_crlf_and_rejects_overlap() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("sample.py");
        let content = b"\xef\xbb\xbfaaa\r\nend\r\n";
        fs::write(&file, content).unwrap();
        let hash = sha256_hex(content);
        let err = patch_exact(tmp.path(), "sample.py", "aa", "x", &hash).unwrap_err();
        assert_eq!(err.code, "ambiguous_match");
        assert_eq!(fs::read(&file).unwrap(), content);
        patch_exact(
            tmp.path(),
            "sample.py",
            "aaa\nend",
            "bbb\nmiddle\nend",
            &hash,
        )
        .unwrap();
        assert_eq!(
            fs::read(&file).unwrap(),
            b"\xef\xbb\xbfbbb\r\nmiddle\r\nend\r\n"
        );
    }

    #[test]
    fn rejects_link_escape() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("safe root");
        let outside = tmp.path().join("outside");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        let target = outside.join("secret.txt");
        fs::write(&target, b"secret").unwrap();
        let hash = sha256_hex(b"secret");
        let assert_blocked = |name: &str| {
            let err = patch_exact(&root, name, "secret", "nope", &hash).unwrap_err();
            assert_eq!(err.code, "symlink_escape");
            assert_eq!(fs::read(&target).unwrap(), b"secret");
        };
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, root.join("link.txt")).unwrap();
            assert_blocked("link.txt");
        }
        #[cfg(windows)]
        {
            // File symlinks can require Developer Mode. Always exercise a
            // real directory junction, even without that privilege.
            let output = std::process::Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/J", "junction", r"..\outside"])
                .current_dir(&root)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            assert_eq!(
                fs::read(root.join("junction/secret.txt")).unwrap(),
                b"secret"
            );
            assert_blocked("junction/secret.txt");
            fs::remove_dir(root.join("junction")).unwrap();
            match std::os::windows::fs::symlink_file(&target, root.join("link.txt")) {
                Ok(()) => assert_blocked("link.txt"),
                Err(e) if e.raw_os_error() == Some(1314) => {
                    eprintln!("File symlink unverified. Junction checked.")
                }
                Err(e) => panic!("{e}"),
            }
        }
    }

    #[test]
    fn read_only_target_is_unchanged() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("guard.txt");
        fs::write(&path, b"keep").unwrap();
        let original = fs::metadata(&path).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&path, readonly).unwrap();
        let err = patch_exact(
            root.path(),
            "guard.txt",
            "keep",
            "lost",
            &sha256_hex(b"keep"),
        )
        .unwrap_err();
        assert_eq!(err.code, "readonly");
        assert_eq!(fs::read(&path).unwrap(), b"keep");
        assert!(fs::metadata(&path).unwrap().permissions().readonly());
        fs::set_permissions(path, original).unwrap();
    }
}
