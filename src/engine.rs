pub mod behavior;
mod change_review;
mod navigation;
mod review_history;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::baseline::{self, Baseline};
use crate::error::{Result, SgError};
use crate::evidence::{self, Status};
use crate::exec::{self, RunSpec};
use crate::graph::{self, Graph};
use crate::index::{self, Index};
use crate::logs::LogStore;
use crate::loopbreak;
use crate::parse;
use crate::patch;
use crate::policy::{Policy, PolicyOrigin};
use crate::risk::{self, Risk};
use crate::rules::{self, Analysis, ChangeKind, FileFact};
use crate::util::{self, sha256_hex};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TaskFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    behavior_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original_dependents: Option<BTreeMap<String, Vec<String>>>,
    #[serde(default)]
    required_suites: Vec<Vec<String>>,
    #[serde(default)]
    strict_repair: bool,
    #[serde(default)]
    baseline_digest: String,
    schema: u32,
    id: String,
    title: String,
    requirements: Vec<String>,
    acceptance: Vec<String>,
    scope: Vec<String>,
    mode: String,
    policy_hash: String,
    protected: BTreeMap<String, String>,
    /// Hash last written by patch_exact. A later patch may replace that byte
    /// string. A hash that matches neither this nor the baseline is a user edit.
    #[serde(default)]
    owned: BTreeMap<String, String>,
}

// Navigation uses an event barrier or a complete content snapshot.
// Verification and finish never use the advisory navigation cache.
struct Navigation {
    digest: String,
    index: Index,
    graph: std::sync::OnceLock<Graph>,
    cycles: std::sync::OnceLock<Vec<Vec<String>>>,
}

struct SuiteHistory {
    key: String,
    failures: BTreeSet<String>,
}

pub struct Engine {
    suite_history: std::sync::Mutex<Option<SuiteHistory>>,
    check_cache: crate::review::CheckCache,
    verification_index: std::sync::Mutex<Option<Index>>,
    watcher: std::sync::Mutex<Option<crate::watch::Monitor>>,
    navigation: std::sync::Mutex<Option<std::sync::Arc<Navigation>>>,
    last_failure: std::sync::Mutex<Option<(String, u32)>>,
    probe_cache: crate::assist::ProbeCache,
    review_hints: std::sync::Mutex<BTreeMap<String, Vec<Value>>>,
    reads: std::sync::Mutex<BTreeSet<String>>,
    pub(crate) edit_keys: std::sync::Mutex<crate::mcp::EditKeys>,
    pub(crate) cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub root: PathBuf,
    pub policy: Policy,
    pub origin: PolicyOrigin,
}

impl Engine {
    pub fn open(root: PathBuf) -> Result<Self> {
        let root = fs::canonicalize(&root).unwrap_or(root);
        fs::create_dir_all(util::resolve_inside(&root, ".slopgate")?)?;
        for sub in [
            "logs",
            "evidence",
            "originals",
            "task.json",
            "baseline.json",
            "index.v3",
        ] {
            util::resolve_inside(&root, &format!(".slopgate/{sub}"))?;
        }
        let (policy, origin) = Policy::load(&root)?;
        Ok(Self {
            check_cache: Default::default(),
            verification_index: Default::default(),
            navigation: Default::default(),
            watcher: Default::default(),
            probe_cache: Default::default(),
            review_hints: Default::default(),
            last_failure: Default::default(),
            suite_history: Default::default(),
            reads: Default::default(),
            edit_keys: Default::default(),
            cancel: None,
            root,
            policy,
            origin,
        })
    }

    pub(crate) fn commands_disabled(&self) -> bool {
        self.policy.allow_patterns.is_empty()
            && self
                .policy
                .allowed_commands
                .as_ref()
                .is_some_and(Vec::is_empty)
    }

    // Never derive executable arguments from the inspected project or model.
    fn approved_python_suite(&self) -> Option<&[String]> {
        if !self.origin.trusted_location || !self.policy.allow_patterns.is_empty() {
            return None;
        }
        let [argv] = self.policy.allowed_commands.as_deref()? else {
            return None;
        };
        if self.policy.required_suites.iter().any(|s| s != argv)
            || !self.policy.binaries.contains(argv.first()?)
            || !matches!(
                exec::test_runner(argv),
                Some(exec::Runner::Pytest | exec::Runner::Unittest)
            )
        {
            return None;
        }
        Some(argv)
    }

    pub fn begin(
        &self,
        title: &str,
        requirements: Vec<String>,
        acceptance: Vec<String>,
        scope: Vec<String>,
        mode: &str,
        base_ref: Option<&str>,
    ) -> Result<Value> {
        self.begin_with(
            title,
            requirements,
            acceptance,
            scope,
            mode,
            base_ref,
            vec![],
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn begin_with(
        &self,
        title: &str,
        requirements: Vec<String>,
        acceptance: Vec<String>,
        scope: Vec<String>,
        mode: &str,
        base_ref: Option<&str>,
        required_suites: Vec<Vec<String>>,
        strict_repair: bool,
    ) -> Result<Value> {
        self.begin_for_paths(
            title,
            requirements,
            acceptance,
            scope,
            mode,
            base_ref,
            required_suites,
            strict_repair,
            &[],
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn begin_for_paths(
        &self,
        title: &str,
        requirements: Vec<String>,
        acceptance: Vec<String>,
        scope: Vec<String>,
        mode: &str,
        base_ref: Option<&str>,
        mut required_suites: Vec<Vec<String>>,
        strict_repair: bool,
        read: &[String],
    ) -> Result<Value> {
        let _lock = util::RepoLock::acquire(&self.root)?;
        required_suites.extend(self.policy.required_suites.clone());
        required_suites.sort();
        required_suites.dedup();
        if required_suites.len() > 32
            || required_suites.iter().any(|s| {
                exec::test_runner(s).is_none()
                    || (!self.policy.allow_patterns.is_empty()
                        && !self
                            .policy
                            .allowed_commands
                            .as_ref()
                            .is_some_and(|a| a.contains(s)))
            })
        {
            return Err(SgError::fail(
                "suites",
                "Expected up to 32 recognized test argv lists.",
            ));
        }
        if strict_repair {
            if required_suites.is_empty() {
                return Err(SgError::fail(
                    "suites",
                    "strict_repair requires required_suites",
                ));
            }
            for suite in &required_suites {
                crate::replay::validate(suite)?;
            }
        }
        let baseline = baseline::capture(&self.root, mode, base_ref)?;
        // Git status only lists dirty files. Compare clean tracked files too.
        let snapshot = if self.policy.component_suites.is_empty() {
            index::snapshot(&self.root, self.policy.max_file_bytes)?
        } else {
            index::refresh(&self.root, self.policy.max_file_bytes, Index::default())?
        };
        let protected = index::file_map(&snapshot);
        let policy_hash = self.policy.hash()?;
        if strict_repair {
            crate::replay::capture(&self.root, &protected)?;
        }
        let mut task = TaskFile {
            behavior_digest: None,
            original_dependents: (!self.policy.component_suites.is_empty())
                .then(|| dependents(&self.root, &snapshot)),
            baseline_digest: String::new(),
            strict_repair,
            required_suites,
            schema: 1,
            id: format!("task-{}", util::unique_id()?),
            title: title.to_string(),
            requirements,
            acceptance,
            scope,
            mode: mode.to_string(),
            policy_hash,
            protected,
            owned: BTreeMap::new(),
        };

        let mut stored = baseline;
        stored.hashes = task.protected.clone();
        stored.preexisting_fingerprints = scan_fingerprints(&self.root, &stored, &task.scope)?;
        if !self.policy.acceptance_tests.is_empty() {
            validate_acceptance(&self.policy, &task, &task.protected)?;
            stored
                .preexisting_fingerprints
                .push(requirement_key(&task)?);
        }
        task.baseline_digest = sha256_hex(&serde_json::to_vec(&stored)?);
        baseline::store(&self.root, &stored)?;
        util::write_json(&self.root.join(".slopgate").join("task.json"), &task)?;
        note_event(
            &self.root,
            json!({
                "tool": "begin_task",
                "status": "PASS",
                "task_id": task.id,
                "scope": task.scope,
            }),
        );
        crate::review::start(&self.root, &task.id)?;
        util::write_json(
            &util::resolve_inside(&self.root, ".slopgate/current-findings.json")?,
            &json!({"task_id":task.id,"verified":false,"findings":[],"ids":[]}),
        )?;
        self.reads.lock().unwrap_or_else(|e| e.into_inner()).clear();
        *self.suite_history.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.last_failure.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let mut started = json!({
            "status": "PASS",
            "task_id": task.id,
            "mode": task.mode,
            "head": stored.head,
            "merge_base": stored.merge_base,
            "dirty": stored.files.len(),
            "worktrees": stored.worktrees.len(),
            "protected": task.protected.len(),
            "notes": stored.notes,
            "policy_trusted": self.origin.trusted_location,
        });
        if !self.policy.acceptance_tests.is_empty() {
            started["independent_suites"] = json!(self.policy.acceptance_tests.len());
            started["next"] = json!("Run check_acceptance after edits, then verify_slop.");
        }
        if task.required_suites.is_empty() {
            if let Some(hint) = crate::project::suggest(
                &self.root,
                &task.protected,
                &self.policy,
                if task.scope.is_empty() {
                    read
                } else {
                    &task.scope
                },
            ) {
                started["suggested_suite"] = hint;
            }
        }
        if !self.policy.capabilities.is_empty() {
            started["behavior_required"] = json!(self.policy.capabilities.len());
            started["next"] = json!(
                "Run capture_behavior before editing. Run verify_behavior on the final tree."
            );
        }
        Ok(started)
    }

    fn navigation(&self) -> Result<std::sync::Arc<Navigation>> {
        let mut cached = self.navigation.lock().unwrap_or_else(|e| e.into_inner());
        let mut watcher = self.watcher.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(ref nav) = *cached {
            if let Some(events) = watcher.as_mut() {
                match events.clean(&self.root) {
                    Some(true) => return Ok(nav.clone()),
                    None => *watcher = None,
                    Some(false) => {
                        if !events.changed.is_empty() {
                            if let Some(index) = index::advisory(
                                &self.root,
                                self.policy.max_file_bytes,
                                &nav.index,
                                &events.changed,
                            ) {
                                let next = std::sync::Arc::new(Navigation {
                                    digest: index::tree_hash(&index),
                                    index,
                                    graph: Default::default(),
                                    cycles: Default::default(),
                                });
                                *cached = Some(next.clone());
                                return Ok(next);
                            }
                        }
                    }
                }
            }
            let snapshot = index::snapshot(&self.root, self.policy.max_file_bytes)?;
            if index::tree_hash(&snapshot) == nav.digest && snapshot.omitted == nav.index.omitted {
                return Ok(nav.clone());
            }
        }
        let index = index::build(&self.root, self.policy.max_file_bytes)?;
        let keep = index.files.len() <= 150_000
            && index.files.iter().map(|f| f.bytes).sum::<u64>() < 512 * 1024 * 1024;
        let nav = std::sync::Arc::new(Navigation {
            digest: index::tree_hash(&index),
            index,
            graph: Default::default(),
            cycles: Default::default(),
        });
        if keep && watcher.is_none() && nav.index.files.len() >= 256 {
            *watcher = crate::watch::Monitor::start(&self.root);
        } else if !keep {
            *watcher = None;
        }
        *cached = keep.then(|| nav.clone());
        Ok(nav)
    }

    pub fn repo_map(
        &self,
        subdir: Option<&str>,
        max_lines: u32,
        cursor: Option<&str>,
    ) -> Result<Value> {
        let max_lines = max_lines.clamp(1, 2000);
        let nav = self.navigation()?;
        let index = &nav.index;
        let (prefix, start) = page_cursor(index, &format!("map:{subdir:?}"), cursor)?;
        let files: Vec<_> = index
            .files
            .iter()
            .filter(|file| {
                subdir
                    .map(|prefix| file.path.starts_with(prefix))
                    .unwrap_or(true)
            })
            .collect();
        let start = start.min(files.len());
        let mut lines = Vec::new();
        let mut remaining = 3800usize;
        for file in files.iter().skip(start).take(max_lines as usize) {
            let mut row = json!({"supported_probes":crate::assist::supported(&file.path),"path":file.path,"language":file.language,"tier":file.tier});
            if let Some(reason) = &file.skipped {
                row["skipped"] = json!(reason);
            }
            if let Some(parsed) = &file.parsed {
                let symbols = &parsed.symbols;
                row["symbols"] = json!(symbols
                    .iter()
                    .take(6)
                    .map(|sym| clip(&sym.name, 64))
                    .collect::<Vec<_>>());
                if symbols.len() > 6 {
                    row["more_symbols"] = json!(symbols.len() - 6);
                }
            }
            let size = row.to_string().len() + 1;
            if size > remaining && !lines.is_empty() {
                break;
            }
            remaining = remaining.saturating_sub(size);
            lines.push(row);
        }
        let end = start + lines.len();
        Ok(
            json!({"lines":lines,"next_cursor":(end<files.len()).then(||format!("{prefix}{end}")),
            "omitted_files":files.len()-end,"omitted":index.omitted}),
        )
    }

    pub fn inspect(
        &self,
        rel: &str,
        start_line: Option<u32>,
        end_line: Option<u32>,
        symbol: Option<&str>,
    ) -> Result<Value> {
        self.inspect_details(rel, start_line, end_line, symbol, true)
    }

    pub(crate) fn inspect_details(
        &self,
        rel: &str,
        start_line: Option<u32>,
        end_line: Option<u32>,
        symbol: Option<&str>,
        full: bool,
    ) -> Result<Value> {
        if start_line == Some(0) || end_line.is_some_and(|end| end < start_line.unwrap_or(1)) {
            return Err(SgError::fail(
                "range",
                "Use one-based lines with end >= start.",
            ));
        }
        let mut page = self.inspect_page(rel, start_line, end_line, symbol, full, None, 3200)?;
        if !full {
            self.reuse_inspection(&mut page);
        }
        Ok(page)
    }

    fn inspection_source(&self, rel: &str) -> Result<(PathBuf, String, String, String)> {
        if rel
            .replace('\\', "/")
            .split('/')
            .any(|s| matches!(s.to_ascii_lowercase().as_str(), ".git" | ".slopgate"))
        {
            return Err(SgError::fail(
                "protected_path",
                "Use read_log or trace for internal data.",
            ));
        }
        let path = util::resolve_inside(&self.root, rel)?;
        let bytes = util::read_bytes_limited(&path, self.policy.max_file_bytes)?;
        if util::looks_binary(&bytes) {
            return Err(SgError::fail("binary", "refusing to inspect a binary file"));
        }
        let hash = sha256_hex(&bytes);
        let raw = String::from_utf8(bytes)
            .map_err(|_| SgError::fail("encoding", "Expected UTF-8 source"))?;
        let text = util::redact(&raw);
        Ok((path, hash, raw, text))
    }

    pub(crate) fn inspect_version(&self, rel: &str) -> Result<Value> {
        let (_, hash, raw, text) = self.inspection_source(rel)?;
        Ok(json!({"path":rel, "expected_hash":hash, "redacted":text != raw}))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn inspect_page(
        &self,
        rel: &str,
        start_line: Option<u32>,
        end_line: Option<u32>,
        symbol: Option<&str>,
        full: bool,
        cursor: Option<&str>,
        budget: usize,
    ) -> Result<Value> {
        if start_line == Some(0)
            || end_line.is_some_and(|n| n < start_line.unwrap_or(1))
            || symbol.is_some() && (start_line.is_some() || end_line.is_some())
        {
            return Err(SgError::fail(
                "range",
                "Select a symbol or a valid one-based inclusive range.",
            ));
        }
        let (path, hash, source, text) = self.inspection_source(rel)?;
        let raw = source.as_str();
        let parsed = (full || symbol.is_some()).then(|| parse::extract(&path, &text));
        let declarations = if symbol.is_some() || full && rel.ends_with(".py") {
            crate::repair::declarations(rel, &text).unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut resolved = None;
        let lines: Vec<&str> = text.lines().collect();
        let (from, last) = if let Some(name) = symbol {
            let matches: Vec<_> = declarations
                .iter()
                .filter(|decl| {
                    decl.name == name
                        || !name.contains('.') && decl.name.rsplit('.').next() == Some(name)
                })
                .collect();
            if matches.len() > 1 {
                let options = matches
                    .iter()
                    .take(8)
                    .map(|entry| clip(&entry.name, 96))
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(SgError::fail("ambiguous_symbol",format!("Multiple declarations: {options}. Use a unique qualified name or line range.")));
            }
            if let Some(decl) = matches.first().copied() {
                resolved = Some(&decl.name);
                (decl.start, decl.end)
            } else {
                let mut items = parsed
                    .as_ref()
                    .ok_or_else(|| SgError::internal("symbol", "Missing parsed symbols"))?
                    .symbols
                    .iter()
                    .filter(|sym| sym.name == name);
                let sym = items
                    .next()
                    .ok_or_else(|| SgError::fail("symbol", "symbol was not found"))?;
                if items.next().is_some() {
                    return Err(SgError::fail(
                        "ambiguous_symbol",
                        "Multiple declarations. Supply a qualified symbol or exact line range.",
                    ));
                }
                (sym.start_line, sym.end_line)
            }
        } else {
            (
                start_line.unwrap_or(1),
                end_line
                    .unwrap_or(lines.len() as u32)
                    .min(lines.len() as u32),
            )
        };
        let key =
            sha256_hex(format!("{hash}:{rel:?}:{start_line:?}:{end_line:?}:{symbol:?}").as_bytes());
        let key = &key[..16];
        let (from, offset) = if let Some(token) = cursor {
            let invalid = || {
                SgError::fail(
                    "stale_cursor",
                    "Reinspect without cursor after a file or selection change.",
                )
            };
            let mut parts = token.split(':');
            if parts.next() != Some(key) {
                return Err(invalid());
            }
            let n = parts
                .next()
                .and_then(|v| v.parse::<u32>().ok())
                .ok_or_else(invalid)?;
            let col = parts
                .next()
                .and_then(|v| v.parse::<usize>().ok())
                .ok_or_else(invalid)?;
            if parts.next().is_some()
                || n < from
                || n > last
                || !lines
                    .get(n as usize - 1)
                    .is_some_and(|l| l.is_char_boundary(col))
            {
                return Err(invalid());
            }
            (n, col)
        } else {
            (from, 0)
        };
        let mut preview = String::new();
        let mut to = from;
        let mut next = None;
        for n in from..=last {
            let start = if n == from { offset } else { 0 };
            let Some(line) = lines.get(n.saturating_sub(1) as usize) else {
                break;
            };
            if n > from {
                if preview.len() + line.len() + 1 > budget || n - from >= 200 {
                    next = Some((n, 0));
                    break;
                }
                preview.push('\n');
            }
            let part = &line[start..];
            let body = clip(part, budget.saturating_sub(preview.len()));
            preview.push_str(body);
            to = n;
            if body.len() < part.len() {
                next = Some((n, start + body.len()));
                break;
            }
        }
        let truncated = next.is_some();
        let mut result = json!({
            "path": rel,
            "expected_hash": hash,"supported_probes":crate::assist::supported(rel),
            "from": from,
            "to": to,
            "truncated": truncated,
            "next": next.map(|(line,_)|line),
            "cursor": next.map(|(line,col)|format!("{key}:{line}:{col}")),
            "redacted":text!=raw,
            "text": preview,
        });
        if matches!(parse::language_of(&path), Some("html")) && text.len() <= 512 * 1024 {
            let summary = crate::syntax::html(&text)?;
            if full || summary["issue_count"] != 0 {
                result["analysis"] = summary;
            }
        }
        if parse::language_of(&path) == Some("sql") && text.len() <= 65536 {
            let summary = crate::syntax::sql(&text, None)?;
            if full || summary["risks"].as_array().is_some_and(|r| !r.is_empty()) {
                result["analysis"] = summary;
            }
        }
        if rel.ends_with(".sql") || rel.ends_with(".py") {
            if let Some(hint) = rules::sqlite_hint(&preview) {
                result["review"] = json!(hint);
            }
        }
        let mut advice = vec![];
        if let Some(h) = result["review"].as_str() {
            advice.push(h.to_owned());
        }
        if preview.contains("sqlite3") || preview.contains("sqlite:") {
            advice.push("Register cleanup immediately. Close every DB handle before unlinking, even on failed assertions. Transaction context alone may leave it open.".into());
        }
        if preview.contains("sorted(")
            || preview.contains(".sort(")
            || preview.to_lowercase().contains("order by")
        {
            advice.push("Shuffle inputs. Make sort keys disagree, include ties and check both sides of a missing boundary.".into());
        }
        if rel.ends_with(".py")
            && preview.contains("urllib.parse")
            && (preview.contains("quote") || preview.contains("urlencode"))
        {
            advice.push("If ordering encoded values, test a pair whose order reverses after encoding, including duplicate keys.".into());
        }
        if rel.ends_with(".py")
            && (preview.contains(".isdecimal(") || preview.contains(".isdigit("))
            && preview.contains("int(")
        {
            advice.push("Test caps on both parsed and fallback paths with default above limit. Strip leading zeros before comparing very long digit strings. Avoid converting unbounded input.".into());
        }
        if raw.len() <= 262144 {
            let key = format!("{hash}:{rel}");
            let mut cache = self.review_hints.lock().unwrap_or_else(|e| e.into_inner());
            if cache.len() >= 64 {
                cache.clear();
            }
            let hints = cache
                .entry(key)
                .or_insert_with(|| crate::assist::review(rel, raw));
            if let Some(hit) = hints.iter().find(|v| {
                v["line"]
                    .as_u64()
                    .is_some_and(|line| line >= from as u64 && line <= to as u64)
            }) {
                advice.push(format!(
                    "Static check {} at line {}. {}",
                    hit["check"].as_str().unwrap_or("review"),
                    hit["line"],
                    hit["review"].as_str().unwrap_or_default()
                ));
            }
        }
        if from == 1
            && matches!(
                path.file_name().and_then(|v| v.to_str()),
                Some("package.json" | "Cargo.toml" | "requirements.txt" | "manifest.json")
            )
            && raw.len() <= 262144
        {
            if let Ok(report) = crate::dependencies::check(
                &self.root,
                &path,
                raw,
                self.policy.max_file_bytes.min(2097152),
            ) {
                if let Some(issue) = report["items"][0]["issue"].as_str() {
                    advice.push(format!("{issue} Use probe kind=dependencies on this file."));
                }
            }
        }
        if !advice.is_empty() {
            result["review"] = json!(advice.join(" "));
        }
        if truncated
            && !full
            && cursor.is_none()
            && start_line.is_none()
            && end_line.is_none()
            && symbol.is_none()
            && budget >= 2400
            && text.len() <= 512 * 1024
        {
            let mut parsed = parse::extract(&path, &text);
            parsed.symbols.retain(|s| s.start_line > to);
            let map = crate::review::outline(&parsed, 480);
            if !map.is_empty() {
                result["remaining_symbols"] = json!(map);
            }
        }
        if let Some(key) = resolved {
            result["symbol"] = json!(key);
        }
        if full && !declarations.is_empty() {
            result["functions"] = json!(declarations
                .iter()
                .take(128)
                .map(|decl| &decl.name)
                .collect::<Vec<_>>());
            if rel.ends_with(".py") {
                if let Some(argv) = self.approved_python_suite() {
                    result["approved_python_suite"] = json!(argv);
                }
                result["body_ranges"] = json!(declarations
                    .iter()
                    .take(128)
                    .filter_map(|d| {
                        Some(json!({"symbol":d.name,"line":d.first_statement?,"end":d.end}))
                    })
                    .collect::<Vec<_>>());
            }
        }
        if let Some(parsed) = parsed.filter(|_| full) {
            result["symbols"]=json!(parsed.symbols.iter().map(|s| json!({"name": s.name, "kind": s.kind, "signature": s.signature, "exported": s.exported, "start_line":s.start_line,"end_line":s.end_line, "confidence": s.confidence, "method": s.method})).collect::<Vec<_>>());
            result["imports"] = json!(parsed.imports);
            result["conventions"] = json!(parsed.conventions);
            result["notes"] = json!(parsed.notes);
        }
        Ok(result)
    }

    // Only client-visible pages count as reads. Compute diagnostics and
    // cross-file links from complete pages before compacting the response.
    pub(crate) fn reuse_inspection(&self, page: &mut Value) {
        let Some(text) = page["text"].as_str() else {
            return;
        };
        let key = sha256_hex(
            format!(
                "{}:{}:{}:{}:{}:{}:{}",
                page["path"],
                page["expected_hash"],
                page["from"],
                page["to"],
                page["cursor"],
                page["symbol"],
                text
            )
            .as_bytes(),
        );
        let mut reads = self.reads.lock().unwrap_or_else(|e| e.into_inner());
        if !reads.contains(&key) {
            if reads.len() >= 256 {
                reads.pop_first();
            }
            reads.insert(key);
            return;
        }
        if let Some(fields) = page.as_object_mut() {
            fields.remove("text");
            fields.remove("remaining_symbols");
            fields.remove("supported_probes");
        }
        page["status"] = json!("UNVERIFIED");
        page["next"] =
            json!("Unchanged. Reuse prior content and this hash. Set full=true to refresh.");
    }

    pub(crate) fn outline(&self, rel: &str) -> Result<Value> {
        let header = self.inspect_page(rel, Some(1), Some(1), None, true, None, 256)?;
        let symbols = header["symbols"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| {
                format!(
                    "{}-{} {}\n",
                    s["start_line"],
                    s["end_line"],
                    s["signature"]
                        .as_str()
                        .unwrap_or("")
                        .lines()
                        .next()
                        .unwrap_or("")
                        .chars()
                        .take(160)
                        .collect::<String>()
                )
            })
            .collect::<String>();
        Ok(
            json!({"path":rel,"supported_probes":crate::assist::supported(rel),"outline":clip(&symbols,1800),"truncated":symbols.len()>1800}),
        )
    }

    pub fn impact(
        &self,
        paths: &[String],
        direction: &str,
        depth: u32,
        cursor: Option<&str>,
    ) -> Result<Value> {
        let depth = depth.clamp(1, 20);
        let nav = self.navigation()?;
        let index = &nav.index;
        let graph = nav
            .graph
            .get_or_init(|| graph_from_index(&self.root, index));
        let seeds = if paths.is_empty() {
            index.files.iter().take(1).map(|f| f.path.clone()).collect()
        } else {
            paths.to_vec()
        };
        let forward = if direction != "reverse" {
            graph::traverse(graph, &seeds, "forward", depth)
        } else {
            vec![]
        };
        let reverse = if direction != "forward" {
            graph::traverse(graph, &seeds, "reverse", depth)
        } else {
            vec![]
        };
        let mut hits = forward;
        hits.extend(reverse);
        let (prefix, start) = page_cursor(
            index,
            &format!("impact:{paths:?}:{direction}:{depth}"),
            cursor,
        )?;
        let start = start.min(hits.len());
        let mut size = 0;
        let page: Vec<_> = hits
            .iter()
            .skip(start)
            .take(50)
            .take_while(|hit| {
                let first = size == 0;
                size += json!(hit).to_string().len();
                first || size <= 3800
            })
            .collect();
        let end = start + page.len();
        let low = hits.iter().any(|hit| hit.confidence == "low");
        let cycles = nav.cycles.get_or_init(|| graph::cycles(graph));
        Ok(json!({
            "hits": page,
            "next_cursor": (end<hits.len()).then(|| format!("{prefix}{end}")),
            "cycles": cycles.iter().take(3).map(|cycle|cycle.iter().take(8).map(|node|clip(node,80)).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "omitted_cycle_nodes":cycles.iter().take(3).map(|c|c.len().saturating_sub(8)).sum::<usize>(),
            "omitted_cycles": cycles.len().saturating_sub(3),
            "incomplete": low,
            "note": if low {"Check dynamic edges with a contract test."} else {"Indexed edges only."},
        }))
    }

    pub(crate) fn preflight_suite(&self, argv: Vec<String>) -> Result<()> {
        let policy = self.policy.hash()?;
        if policy != Policy::load(&self.root)?.0.hash()?
            || optional_task(&self.root)?.is_some_and(|t| t.policy_hash != policy)
        {
            return Err(SgError::fail(
                "policy_changed",
                "Reopen after a policy change.",
            ));
        }
        if exec::test_runner(&argv).is_none() {
            return Err(SgError::fail("args", "Choose a recognized suite."));
        }
        exec::preflight(
            &self.root,
            &self.policy,
            &RunSpec {
                argv,
                cwd: self.root.clone(),
                timeout: Duration::from_millis(self.policy.command_timeout_ms),
                network: false,
                extra_env: vec![],
                max_output: self.policy.max_log_bytes,
                shell: false,
                hermetic: true,
                cancel: crate::mcp::cancellation().or_else(|| self.cancel.clone()),
            },
        )?;
        Ok(())
    }

    pub(crate) fn failure_guidance(&self) -> Option<String> {
        let task = load_task(&self.root).ok()?;
        if !task.strict_repair || task.scope.len() != 2 || !task.scope[0].ends_with(".py") {
            return None;
        }
        let page = |path: &str| {
            self.inspect_page(path, None, None, None, false, None, 3200)
                .ok()
        };
        let source = page(&task.scope[0])?;
        let tests = page(&task.scope[1])?;
        let hint = crate::repair_guidance::guidance(
            self,
            source["text"].as_str()?,
            tests["text"].as_str()?,
        );
        (!hint.is_empty()).then_some(hint)
    }

    pub(crate) fn is_repair_suite(&self, argv: &[String]) -> Result<bool> {
        let task = load_task(&self.root)?;
        Ok(task.strict_repair && task.required_suites.iter().any(|s| s == argv))
    }

    pub(crate) fn transaction(&self, args: &Value) -> Result<Value> {
        let _lock = util::RepoLock::acquire(&self.root)?;
        let mut task = load_task(&self.root)?;
        if task.policy_hash != self.policy.hash()?
            || task.policy_hash != Policy::load(&self.root)?.0.hash()?
        {
            return Err(SgError::fail(
                "policy_changed",
                "Reopen after policy change",
            ));
        }
        let owned = task.owned.clone();
        let scope = task.scope.clone();
        let protected = task.protected.clone();
        patch::transaction(
            &self.root,
            args,
            self.policy.max_file_bytes,
            |path, hash| {
                if (scope.is_empty() && hash.is_none()) || !path_in_scope(path, &scope) {
                    return Err(SgError::fail(
                        "outside_scope",
                        format!("{path} requires explicit task scope"),
                    ));
                }
                let prior = owned
                    .get(path)
                    .or_else(|| protected.get(path))
                    .filter(|h| !h.is_empty())
                    .map(String::as_str);
                if prior != hash {
                    return Err(SgError::fail(
                        "user_edit",
                        format!("Task does not own this version of {path}"),
                    ));
                }
                Ok(())
            },
            |changes| {
                for (path, hash) in changes {
                    task.owned
                        .insert(path.clone(), hash.clone().unwrap_or_default());
                }
                util::write_json(&self.root.join(".slopgate/task.json"), &task)
            },
        )
    }
    pub fn patch_batch(&self, edits: &[patch::Edit]) -> Result<Value> {
        self.patch_batch_checked(edits, None)
    }

    pub(crate) fn patch_batch_checked(
        &self,
        edits: &[patch::Edit],
        trial: Option<&[String]>,
    ) -> Result<Value> {
        let _lock = util::RepoLock::acquire(&self.root)?;
        let mut task = load_task(&self.root)?;
        for e in edits {
            let key = e.path.replace('\\', "/");
            if !task.scope.is_empty() && !path_in_scope(&key, &task.scope) {
                return Err(SgError::fail(
                    "outside_scope",
                    format!("{key} is outside the task scope"),
                ));
            }
            if task.owned.get(&key).or_else(|| task.protected.get(&key)) != Some(&e.expected_hash) {
                return Err(SgError::fail(
                    "user_edit",
                    format!("Inspect {key}. It changed outside the task or is not indexed."),
                ));
            }
        }
        let evaluation = if let Some(argv) = trial {
            if self.root.join(".slopgate/batch.json").try_exists()? {
                return Err(SgError::fail(
                    "batch_pending",
                    "Recover the pending batch first.",
                ));
            }
            let report = crate::replay::evaluate_repair(self, edits, argv)?;
            if report["retained"] != true {
                return Ok(json!({"status":"REJECTED","evaluation":report}));
            }
            Some(report)
        } else {
            None
        };
        let reports = patch::batch(&self.root, edits)?;
        for report in &reports {
            task.owned
                .insert(report.path.clone(), report.after_hash.clone());
        }
        util::write_json(&self.root.join(".slopgate/task.json"), &task)?;
        let mut result = json!(reports[0]);
        if let Some(report) = evaluation {
            result["evaluation"] = report;
        }
        result["also"] = json!(reports[1..]
            .iter()
            .map(|r| json!({"path":r.path,"after_hash":r.after_hash}))
            .collect::<Vec<_>>());
        Ok(result)
    }

    pub fn patch_exact(
        &self,
        rel: &str,
        search: &str,
        replace: &str,
        expected_hash: &str,
        allow_preexisting: bool,
        replace_path: Option<&str>,
    ) -> Result<Value> {
        self.guarded_edit(
            rel,
            Some(search),
            replace,
            expected_hash,
            allow_preexisting,
            replace_path,
            None,
        )
    }

    pub(crate) fn append_exact(&self, rel: &str, text: &str, expected_hash: &str) -> Result<Value> {
        self.guarded_edit(rel, None, text, expected_hash, false, None, None)
    }

    pub(crate) fn stage_python(
        &self,
        rel: &str,
        original: &str,
        candidate: &str,
        expected_hash: &str,
        stage: &crate::replay::Stage,
    ) -> Result<Value> {
        self.guarded_edit(
            rel,
            Some(original),
            candidate,
            expected_hash,
            false,
            None,
            Some(stage),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn guarded_edit(
        &self,
        rel: &str,
        search: Option<&str>,
        replace: &str,
        expected_hash: &str,
        allow_preexisting: bool,
        replace_path: Option<&str>,
        stage: Option<&crate::replay::Stage>,
    ) -> Result<Value> {
        let append = search.is_none();
        let search = search.unwrap_or_default();
        let _lock = util::RepoLock::acquire(&self.root)?;
        if self.root.join(".slopgate/batch.json").try_exists()? {
            return Err(SgError::fail(
                "batch_pending",
                "Recover the pending batch first.",
            ));
        }
        let norm = rel.replace('\\', "/");
        let rel = norm.as_str();
        if let Some(task) = optional_task(&self.root)? {
            if !task.protected.contains_key(rel)
                && !task.owned.contains_key(rel)
                && !allow_preexisting
            {
                return Err(SgError::fail("untracked_edit","Target was absent or omitted at task start. Inspect before overriding explicitly."));
            }
            if let Some(previous) = task.protected.get(rel).or_else(|| task.owned.get(rel)) {
                let path = util::resolve_inside(&self.root, rel)?;
                let current = sha256_hex(&util::read_bytes_limited(
                    &path,
                    self.policy.max_file_bytes,
                )?);
                let owned_now = task.owned.get(rel).map(String::as_str) == Some(current.as_str());
                if (current != *previous || task.owned.contains_key(rel))
                    && !owned_now
                    && !allow_preexisting
                {
                    note_event(
                        &self.root,
                        json!({"tool": "patch_exact", "status": "FAIL", "code": "user_edit", "path": rel}),
                    );
                    return Err(SgError::fail(
                        "user_edit",
                        "the file changed outside patch_exact; refusing to overwrite that edit",
                    ));
                }
            }
            if !task.scope.is_empty() && !path_in_scope(rel, &task.scope) {
                note_event(
                    &self.root,
                    json!({"tool": "patch_exact", "status": "FAIL", "code": "outside_scope", "path": rel}),
                );
                return Err(SgError::fail(
                    "outside_scope",
                    "patch target is outside the task scope",
                ));
            }
        }
        let replacement = if let Some(staged) = replace_path {
            let staged_path = util::resolve_inside(&self.root, staged)?;
            if staged
                .replace('\\', "/")
                .split('/')
                .any(|p| matches!(p.to_ascii_lowercase().as_str(), ".slopgate" | ".git"))
            {
                return Err(SgError::fail(
                    "protected_path",
                    "Choose a project replacement file",
                ));
            }
            String::from_utf8(util::read_bytes_limited(
                &staged_path,
                self.policy.max_file_bytes,
            )?)
            .map_err(|_| SgError::fail("patch_encoding", "replacement file is not utf-8"))?
        } else {
            replace.to_string()
        };
        let needle = if search.is_empty() && !append {
            if replace_path.is_none() {
                return Err(SgError::fail(
                    "empty_search",
                    "search text must be non-empty",
                ));
            }
            let path = util::resolve_inside(&self.root, rel)?;
            String::from_utf8(util::read_bytes_limited(&path, self.policy.max_file_bytes)?)
                .map_err(|_| SgError::fail("patch_encoding", "target file is not utf-8"))?
        } else {
            search.to_string()
        };
        // Hold the normal edit lock through evaluation. The final write still
        // checks the original hash even if a non-cooperating editor intervened.
        let mut timing = Value::Null;
        if let Some(spec) = stage {
            let edit = patch::Edit {
                path: rel.to_owned(),
                expected_hash: expected_hash.to_owned(),
                search: needle.clone(),
                replace: replacement.clone(),
            };
            let evaluation = crate::replay::evaluate_staged(self, edit, spec)?;
            if evaluation["reproduced"] != true || evaluation["candidate_failures"] != 0 {
                return Ok(json!({"status":"REJECTED", "evaluation":evaluation}));
            }
            timing = evaluation["timing_ms"].clone();
        }
        let applied = if append {
            patch::append(&self.root, rel, &replacement, expected_hash)
        } else {
            patch::patch_exact(&self.root, rel, &needle, &replacement, expected_hash)
        };
        let report = match applied {
            Ok(report) => report,
            Err(err) => {
                let task_id = optional_task(&self.root)?
                    .map(|task| task.id)
                    .unwrap_or_default();
                let decision = loopbreak::observe(
                    &self.root,
                    &["patch_exact".into(), rel.replace('\\', "/")],
                    &sha256_hex(
                        format!("{task_id}:{needle:?}:{replacement:?}:{expected_hash}").as_bytes(),
                    ),
                    err.code,
                    "patch",
                )?;
                let err = if decision.repeats >= 3 {
                    SgError::fail(
                        "repeat",
                        format!(
                            "This patch already failed {} times. Stop. Do not call patch_exact or the shell again for the same search.",
                            decision.repeats
                        ),
                    )
                } else {
                    err
                };
                note_event(
                    &self.root,
                    json!({"tool": "patch_exact", "status": "FAIL", "code": err.code, "path": rel}),
                );
                return Err(err);
            }
        };
        if let Some(mut task) = optional_task(&self.root)? {
            task.owned
                .insert(rel.to_string(), report.after_hash.clone());
            util::write_json(&self.root.join(".slopgate").join("task.json"), &task)?;
        }
        note_event(
            &self.root,
            json!({"tool": "patch_exact", "status": "PASS", "path": rel}),
        );
        let mut result = json!(report);
        if stage.is_some() {
            result["staged"] = json!(true);
            result["timing_ms"] = timing;
        }
        Ok(result)
    }

    pub(crate) fn isolate_selection(
        &self,
        argv: Vec<String>,
        dir: &str,
        timeout: Option<u64>,
    ) -> Result<Value> {
        let _lock = util::RepoLock::acquire(&self.root)?;
        if Policy::load(&self.root)?.0.hash()? != self.policy.hash()? {
            return Err(SgError::fail(
                "policy_changed",
                "Reopen after policy change",
            ));
        }
        let cwd = util::resolve_inside(&self.root, dir)?;
        let spec = RunSpec {
            argv,
            cwd,
            timeout: Duration::from_millis(
                timeout
                    .unwrap_or(self.policy.command_timeout_ms)
                    .min(self.policy.command_timeout_ms),
            ),
            network: false,
            extra_env: exec::suite_env(),
            max_output: self.policy.max_log_bytes,
            shell: false,
            hermetic: true,
            cancel: crate::mcp::cancellation(),
        };
        if !self
            .policy
            .allow_patterns
            .iter()
            .any(|p| p.allows(&self.root, &spec))
        {
            return Err(SgError::fail(
                "command_denied",
                "Subdirectory runs require a matching command template",
            ));
        }
        let mut result = json!(exec::run_recorded(&self.root, &self.policy, &spec, true)?);
        result["gate_evidence"] = json!(false);
        result["outcome"] = json!("diagnostic_only");
        Ok(result)
    }
    pub fn run_smart(
        &self,
        argv: Vec<String>,
        timeout_ms: Option<u64>,
        network: bool,
        shell: bool,
        hermetic: bool,
    ) -> Result<Value> {
        if argv
            .iter()
            .any(|arg| arg == "-c" || arg == "/c" || arg == "--")
            && shell
            && !self.policy.shell_approved
        {
            return Err(SgError::fail(
                "shell_disabled",
                "legacy shell strings are rejected",
            ));
        }
        let timeout = Duration::from_millis(
            timeout_ms
                .unwrap_or(self.policy.command_timeout_ms)
                .min(3_600_000),
        );
        let _lock = util::RepoLock::acquire(&self.root)?;
        let task = optional_task(&self.root)?;
        let policy_hash = self.policy.hash()?;
        if policy_hash != Policy::load(&self.root)?.0.hash()?
            || task.as_ref().is_some_and(|t| t.policy_hash != policy_hash)
        {
            return Err(SgError::fail(
                "policy_changed",
                "Reopen after a policy change.",
            ));
        }
        let acceptance = self.policy.acceptance_tests.iter().find(|t| t.argv == argv);
        if acceptance.is_some() && (network || shell || !hermetic) {
            return Err(SgError::fail(
                "acceptance_policy",
                "Independent checks require hermetic local test argv.",
            ));
        }
        let runner = exec::test_runner(&argv).is_some();
        let strict = task
            .as_ref()
            .filter(|t| t.strict_repair && t.required_suites.contains(&argv));
        let actual = argv.clone();
        if strict.is_some() && (network || shell || !hermetic) {
            return Err(SgError::fail(
                "strict",
                "Strict replay requires local hermetic argv.",
            ));
        }
        let mut coverage = None;
        let before = if runner {
            let start = index::snapshot(&self.root, self.policy.max_file_bytes)?;
            if acceptance.is_some() {
                let t = task.as_ref().ok_or_else(|| {
                    SgError::unverified("no_task", "Call begin_task before acceptance checks.")
                })?;
                verify_acceptance_inputs(&self.root, &self.policy, t, &start)?;
            }
            if let Some(t) = strict
                .filter(|_| matches!(exec::test_runner(&actual), Some(exec::Runner::Unittest)))
            {
                let mut changed = BTreeMap::new();
                for f in &start.files {
                    if f.path.ends_with(".py")
                        && !is_test_path(&f.path)
                        && t.protected.get(&f.path) != Some(&f.hash)
                    {
                        if let Some(hash) = t.protected.get(&f.path) {
                            let original = util::resolve_inside(
                                &self.root,
                                &format!(".slopgate/originals/{hash}"),
                            )?;
                            if hash.len() != 64
                                || !hash.bytes().all(|b| b.is_ascii_hexdigit())
                                || sha256_hex(&fs::read(original)?) != *hash
                            {
                                return Err(SgError::unverified("coverage", "Changed baseline."));
                            }
                        }
                        changed.insert(&f.path, t.protected.get(&f.path));
                    }
                }
                let inputs = serde_json::to_string(&changed)?;
                if inputs.len() >= 16000 {
                    return Err(SgError::unverified(
                        "coverage",
                        "Split this repair into smaller scopes for changed-line tracing.",
                    ));
                }
                if !changed.is_empty() {
                    coverage = Some(inputs);
                }
            }
            Some(index::tree_hash(&start))
        } else {
            None
        };
        let spec = RunSpec {
            argv: actual,
            cwd: self.root.clone(),
            timeout: timeout.min(Duration::from_millis(self.policy.command_timeout_ms)),
            network,
            extra_env: exec::suite_env(),
            max_output: self.policy.max_log_bytes,
            shell,
            hermetic,
            cancel: crate::mcp::cancellation().or_else(|| self.cancel.clone()),
        };
        let mut receipt =
            exec::run_with_coverage(&self.root, &self.policy, &spec, runner, coverage.as_deref())?;
        let mut snapshot = if runner {
            index::snapshot(&self.root, self.policy.max_file_bytes)?
        } else {
            Index::default()
        };
        let mut inputs = vec![
            format!("env:{}", receipt.environment_hash),
            format!("out:{}", receipt.stdout_sha256),
            format!("err:{}", receipt.stderr_sha256),
        ];
        let mut reason = None;
        if let Some(hash) = &receipt.case_digest {
            inputs.push(format!("cases:{hash}"));
        }
        if let Some(cases) = &receipt.cases {
            if !cases.version.is_empty() {
                inputs.push(format!("python:{}", cases.version));
            }
        }
        if runner && receipt.exit == Some(0) && receipt.status == "UNVERIFIED" && !receipt.truncated
        {
            reason=Some("Test report is missing or inconsistent with runner counts. Check the recorded results.".to_owned());
        }
        if let Some(t) = &task {
            inputs.push(task_fingerprint(t)?);
        }
        if let Some(test) = acceptance.filter(|_| receipt.status == "PASS") {
            let valid = crate::replay::outcome(&receipt, false)
                .is_ok_and(|(ids, _)| test.cases.iter().all(|id| ids.contains(id)));
            if valid {
                inputs.push("independent:passed".into());
            } else {
                receipt.status = "UNVERIFIED".into();
                reason=Some("Missing required test IDs, incomplete results or skipped tests in independent suite.".into());
            }
        }
        if let Some(t) = strict.filter(|_| receipt.status == "PASS") {
            let proof = if coverage.is_some()
                && receipt
                    .cases
                    .as_ref()
                    .and_then(|c| c.changed_lines.as_ref())
                    .is_none_or(|c| c.hit > c.eligible || c.eligible > 0 && c.hit == 0)
            {
                Err(SgError::unverified(
                    "coverage",
                    "No execution evidence for changed Python lines. Exercise the modified path.",
                ))
            } else {
                crate::replay::prove(
                    &self.root,
                    &self.policy,
                    &t.protected,
                    &index::file_map(&snapshot),
                    &spec,
                    &receipt,
                )
            };
            match proof {
                Ok(proof) => inputs.extend(proof),
                Err(e) => {
                    receipt.status = "UNVERIFIED".into();
                    reason = Some(e.message);
                }
            }
            snapshot = index::snapshot(&self.root, self.policy.max_file_bytes)?;
        }
        let tree = if runner {
            index::tree_hash(&snapshot)
        } else {
            "command-only".to_string()
        };
        let changed_during_run = before.is_some_and(|hash| hash != tree);
        if changed_during_run {
            receipt.test_passed = None;
            receipt.status = "UNVERIFIED".into();
        }
        let mut evidence = evidence::bind(
            task.as_ref().map(|t| t.id.as_str()).unwrap_or("none"),
            if runner { "test" } else { "command" },
            Status::parse(&receipt.status),
            &tree,
            &self.policy.hash()?,
            &argv,
            &format!(
                "{}-{}:{}",
                std::env::consts::OS,
                std::env::consts::ARCH,
                receipt.runner_hash
            ),
            receipt.hermetic,
            &inputs,
            receipt.exit,
            receipt.duration_ms,
            Some(receipt.id.clone()),
        );
        evidence.test_passed = receipt.test_passed;
        if let Some(c) = &receipt.cases {
            evidence.test_discovered = u32::try_from(c.ids.len()).ok();
            evidence.test_failed = u32::try_from(c.errors + c.failures).ok();
        }
        evidence::store(&self.root, &evidence)?;
        let mut result = serde_json::to_value(&receipt)?;
        result["outcome"] = json!(if receipt.cancelled {
            "cancelled"
        } else if receipt.timed_out {
            "timeout"
        } else if receipt.truncated || changed_during_run {
            "incomplete"
        } else if exec::compile_only(&argv) {
            if receipt.exit == Some(0) {
                "compiled_only"
            } else {
                "compile_error"
            }
        } else if receipt.status == "UNVERIFIED" {
            "missing_evidence"
        } else if receipt.status == "PASS" {
            if runner {
                "tests_passed"
            } else {
                "command_passed"
            }
        } else if receipt.cases.as_ref().is_some_and(|c| c.errors > 0) {
            "test_error"
        } else if receipt.cases.as_ref().is_some_and(|c| c.failures > 0) {
            "assertion_failure"
        } else {
            "command_failed"
        });
        if result["outcome"] == "compiled_only" {
            result["reason"] =
                json!("Compiled only. Run cargo test without --no-run for test evidence.");
        }
        if let Some(c) = &receipt.cases {
            if let Some(counts) = &c.changed_lines {
                result["changed_lines"] = json!(counts);
            }
            result["test_discovered"] = json!(c.ids.len());
            result["test_skipped"] = json!(c.skipped);
            result["test_failed"] = json!(c.failures + c.errors + c.unexpected);
            if !c.assertions.is_empty() {
                result["failing_tests"] = json!(c
                    .assertions
                    .iter()
                    .take(3)
                    .map(|s| clip(&util::redact(s), 120).to_owned())
                    .collect::<Vec<_>>());
            }
        }
        if let Some(r) = reason {
            result["reason"] = json!(r);
        }
        if strict.is_some() {
            result["mutants_detected"] =
                json!(inputs.iter().filter(|p| p.starts_with("mutation:")).count());
            result["reproductions"] =
                json!(inputs.iter().filter(|p| p.starts_with("red:")).count());
        }
        if changed_during_run {
            result["reason"] =
                json!("Indexed files changed during the run. Rerun on a stable tree.");
        }
        // Advisory only. Never turn a partial or changed suite into evidence.
        if !changed_during_run && !receipt.cancelled && !receipt.timed_out {
            if let Ok((ids, failures)) = crate::replay::outcome(&receipt, receipt.status == "FAIL")
            {
                let key = sha256_hex(&serde_json::to_vec(&(
                    &argv,
                    &receipt.cwd,
                    &receipt.environment_hash,
                    &receipt.runner_hash,
                    task.as_ref().map(|v| &v.id),
                    ids,
                ))?);
                let mut history = self.suite_history.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(prior) = history.as_ref().filter(|old| old.key == key) {
                    let mut added = failures.difference(&prior.failures).peekable();
                    if added.peek().is_some() {
                        result["newly_failing"] = json!(added
                            .take(3)
                            .map(|id| clip(&util::redact(id), 120).to_owned())
                            .collect::<Vec<_>>());
                    }
                }
                *history = Some(SuiteHistory { key, failures });
            }
        }
        let mut last = self.last_failure.lock().unwrap_or_else(|e| e.into_inner());
        if result["status"] == "PASS" {
            *last = None;
        } else {
            let previews = format!(
                "{}\n{}\n{}",
                result["reason"].as_str().unwrap_or(""),
                result["stderr_preview"].as_str().unwrap_or(""),
                result["stdout_preview"].as_str().unwrap_or("")
            );
            let mut recovery=crate::diagnosis::primary(&previews).unwrap_or_else(||{
                if result["timed_out"]==true{json!({"kind":"timeout","next":"Isolate the slow case and check for blocked child processes."})}
                else if result["status"]=="UNVERIFIED"{json!({"kind":"evidence","next":"Check the evidence gap before rerunning the suite."})}
                else{json!({"kind":"command","next":"Inspect the first failing case in the command log."})}
            });
            if receipt.cancelled || receipt.timed_out {
                recovery = json!({"kind":result["outcome"], "next":"Check child processes and isolate the slow case before retrying."});
            }
            if matches!(recovery["kind"].as_str(), Some("assertion" | "command")) {
                if let Some(test) = result["failing_tests"].get(0).and_then(Value::as_str) {
                    recovery["case"] = json!(test);
                    recovery["next"] =
                        json!("Inspect this failing case and its expected value before rerunning.");
                }
            }
            if let Some(detail) = crate::diagnosis::repair_detail(
                recovery["cause"].as_str().unwrap_or(&previews),
                recovery["kind"].as_str().unwrap_or(""),
            ) {
                recovery["next"] = json!(detail);
            }
            let decision = loopbreak::observe(
                &self.root,
                &argv,
                task.as_ref().map_or("adhoc", |t| t.id.as_str()),
                recovery["cause"].as_str().unwrap_or(&previews),
                &tree,
            )?;
            let repeats = decision.repeats;
            *last = Some((decision.fingerprint, repeats));
            if repeats >= 2 {
                recovery["repeat"] = json!(repeats);
                recovery["retry_unchanged"] = json!(false);
                recovery["next"] = if repeats == 2
                    && recovery["kind"] != "assertion"
                    && recovery["kind"] != "command"
                {
                    json!(format!(
                        "Same failure. {}",
                        recovery["next"]
                            .as_str()
                            .unwrap_or("Inspect the first error.")
                    ))
                } else if repeats == 2 {
                    json!("Same failure. Isolate one failing case before another full run.")
                } else {
                    json!("Stop retrying unchanged inputs. Change the hypothesis or report the blocker.")
                };
            }
            if result["status"] == "FAIL" && repeats <= 2 {
                if let Some(hint) = task
                    .as_ref()
                    .and_then(|t| crate::repair::hint(self, &t.scope, &previews, repeats > 1))
                {
                    result["repair_hint"] = json!(hint);
                }
            }
            result["recovery"] = recovery;
        }
        Ok(result)
    }

    pub fn read_log(
        &self,
        id: &str,
        start_line: Option<u64>,
        count: Option<u64>,
        byte_start: Option<u64>,
        byte_len: Option<u64>,
        stream: &str,
    ) -> Result<Value> {
        LogStore::new(&self.root)?.read(id, start_line, count, byte_start, byte_len, stream)
    }

    pub fn find_docs(
        &self,
        query: &str,
        package: Option<&str>,
        version: Option<&str>,
        network: bool,
    ) -> Result<Value> {
        crate::docs::find(&self.root, &self.policy, query, package, version, network)
    }

    pub fn diagnose(&self, stderr: &str, command: Vec<String>) -> Result<Value> {
        let decision = loopbreak::observe(
            &self.root,
            &command,
            "",
            stderr,
            &current_tree_hash(&self.root).unwrap_or_default(),
        )?;
        Ok(crate::diagnosis::diagnose(&command, stderr, &decision))
    }

    pub fn playbook(&self, topic: &str) -> Value {
        json!(crate::diagnosis::playbook(topic))
    }

    pub fn check_acceptance(&self) -> Result<Value> {
        let task = load_task(&self.root)?;
        if self.policy.acceptance_tests.is_empty() {
            return Ok(
                json!({"status":"UNVERIFIED","covered":0,"requirements":task.requirements.len(),"next":"Configure acceptance_tests in an external SLOPGATE_POLICY with case IDs and file hashes."}),
            );
        }
        let snapshot = index::snapshot(&self.root, self.policy.max_file_bytes)?;
        verify_acceptance_inputs(&self.root, &self.policy, &task, &snapshot)?;
        let mut results = vec![];
        for test in &self.policy.acceptance_tests {
            let run = self.run_smart(test.argv.clone(), None, false, false, true)?;
            results.push(json!({"status":run["status"],"log_id":run["id"],"requirements":test.requirements.iter().map(|s|util::redact(s)).collect::<Vec<_>>(),"passed":run["test_passed"],"reason":run["reason"]}));
        }
        let _lock = util::RepoLock::acquire(&self.root)?;
        let now = index::snapshot(&self.root, self.policy.max_file_bytes)?;
        if task_fingerprint(&load_task(&self.root)?)? != task_fingerprint(&task)?
            || index::tree_hash(&snapshot) != index::tree_hash(&now)
        {
            return Err(SgError::unverified(
                "tree_changed",
                "Inputs changed during independent checks. Repeat on a stable tree.",
            ));
        }
        let checks = suite_checks(
            &self.root,
            &self.policy,
            &evidence::for_task(&self.root, &task.id)?,
            &task,
            &index::tree_hash(&now),
            &now,
        )?;
        let ok = self
            .policy
            .acceptance_tests
            .iter()
            .all(|s| checks.accepted.contains(&s.argv))
            && results.iter().all(|r| r["status"] == "PASS");
        let status = if ok {
            "PASS"
        } else if results.iter().any(|r| r["status"] == "FAIL") {
            "FAIL"
        } else {
            "UNVERIFIED"
        };
        Ok(
            json!({"status":status,"task_id":task.id,"suites":results,"next":if ok{"Run verify_slop before finishing."}else{"Inspect the failed suite log. Check required case IDs and pinned inputs."}}),
        )
    }

    pub fn check_callers(&self) -> Result<Value> {
        let _lock = util::RepoLock::acquire(&self.root)?;
        let task = load_task(&self.root)?;
        let index = index::build(&self.root, self.policy.max_file_bytes)?;
        let baseline = baseline::load(&self.root)?;
        let analysis = build_analysis(
            &self.root,
            &task,
            &index,
            &Graph::default(),
            &task.scope,
            true,
            &self.policy.layer_rules,
        )?;
        let mut hits = crate::contracts::check(
            &self.root,
            &analysis,
            &index,
            &baseline.preexisting_fingerprints,
        )?;
        hits.extend(crate::contracts::native(&self.root, &self.policy, &index)?);
        let blocking = hits.iter().filter(|f| f.blocking).count();
        let findings:Vec<_>=hits.iter().take(24).map(|f|json!({"path":f.path,"line":f.line,"blocking":f.blocking,"why":util::redact(&f.message),"fix":f.remediation})).collect();
        Ok(
            json!({"status":if blocking>0{"FAIL"}else if !hits.is_empty(){"REVIEW"}else{"NO_FINDINGS"},"scope":"Captured Python signatures and return shapes, ES imports, local re-exports, schema changes and configured native checks.","total":hits.len(),"blocking":blocking,"findings":findings}),
        )
    }

    pub fn verify(&self, scope: Option<&str>) -> Result<Value> {
        let _lock = util::RepoLock::acquire(&self.root)?;
        if self.root.join(".slopgate/batch.json").try_exists()? {
            return Err(SgError::fail(
                "batch_pending",
                "Recover the pending batch first.",
            ));
        }
        let task = match load_task(&self.root) {
            Ok(t) => t,
            Err(err) if err.code == "no_task" => TaskFile {
                behavior_digest: None,
                original_dependents: None,
                schema: 1,
                id: "adhoc".into(),
                baseline_digest: String::new(),
                strict_repair: false,
                required_suites: self.policy.required_suites.clone(),
                title: String::new(),
                requirements: vec![],
                acceptance: vec![],
                scope: vec![],
                mode: "baseline".into(),
                policy_hash: self.policy.hash()?,
                protected: BTreeMap::new(),
                owned: BTreeMap::new(),
            },
            Err(err) => return Err(err),
        };
        if task.policy_hash != self.policy.hash()?
            || task.policy_hash != Policy::load(&self.root)?.0.hash()?
        {
            return Err(SgError::fail(
                "policy_changed",
                "policy hash changed after begin_task",
            ));
        }
        let prior = self
            .verification_index
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let index = if let Some(index) = prior {
            index::refresh(&self.root, self.policy.max_file_bytes, index)?
        } else {
            if self.policy.component_suites.is_empty() {
                index::build(&self.root, self.policy.max_file_bytes)?
            } else {
                index::refresh(&self.root, self.policy.max_file_bytes, Index::default())?
            }
        };
        // Verification needs cross-file cycles and layer edges only. Symbol containment is
        // excluded from both queries and remains available through navigation.
        let mut graph = Graph {
            schema: 1,
            ..Graph::default()
        };
        graph::configure(&mut graph, &self.root);
        for file in &index.files {
            graph.node(&file.path, "file", &file.language, false);
        }
        for file in &index.files {
            if let Some(parsed) = &file.parsed {
                graph::dependencies(&mut graph, &file.path, parsed);
            }
        }
        let scopes = match scope {
            Some(prefix) => vec![prefix.to_string()],
            None => task.scope.clone(),
        };
        let analysis = build_analysis(
            &self.root,
            &task,
            &index,
            &graph,
            &scopes,
            scope.is_none(),
            &self.policy.layer_rules,
        )?;
        let tree = index::tree_hash(&index);
        let (mut report, cached) = self.check_cache.evaluate(
            &analysis,
            &tree,
            &task_fingerprint(&task)?,
            &task.policy_hash,
        )?;
        if task.id != "adhoc" {
            let baseline = baseline::load(&self.root)?;
            for f in crate::contracts::check(
                &self.root,
                &analysis,
                &index,
                &baseline.preexisting_fingerprints,
            )?
            .into_iter()
            .chain(crate::contracts::native(&self.root, &self.policy, &index)?)
            {
                if f.blocking {
                    report.blocking += 1;
                } else {
                    report.warnings += 1;
                }
                report.findings.push(f);
            }
        }
        let risk = risk::classify(
            &analysis
                .files
                .iter()
                .map(|f| f.path.clone())
                .collect::<Vec<_>>(),
            &[],
        );
        if risk.level.at_least(Risk::Critical) && task.acceptance.is_empty() {
            report.status = Status::Unverified;
            report.findings.push(rules::Finding {
                rule_id: 100,
                slug: "false_completion".into(),
                title: "Critical change has no acceptance criteria".into(),
                class: "V".into(),
                blocking: false,
                disposition: "new".into(),
                path: "task".into(),
                line: 1,
                message: "critical risk requires acceptance evidence".into(),
                diagnostic: "No acceptance criteria were recorded.".into(),
                remediation: "Add acceptance criteria and an independent check.".into(),
                applicability: "applicable".into(),
            });
        }
        let mut receipts = evidence::for_task(&self.root, &task.id)?;
        for receipt in receipts.iter_mut().filter(|r| !r.invalidated) {
            evidence::invalidate_stale(std::slice::from_mut(receipt), &tree, &task.policy_hash);
            if receipt.invalidated {
                evidence::store(&self.root, receipt)?;
            }
        }
        if report.blocking > 0 {
            report.status = Status::Fail;
        } else if report.status == Status::Pass
            && analysis.native_unverified.iter().any(|_| true)
            && self.policy.fail_closed_unverified
            && risk.level.at_least(Risk::Medium)
        {
            report.status = Status::Unverified;
        }
        let untouched = report.status == Status::Pass && scoped_files_unchanged(&index, &task);
        if untouched {
            report.status = Status::Unverified;
            let path = task
                .scope
                .first()
                .cloned()
                .unwrap_or_else(|| "scope".into());
            report.findings.push(rules::Finding {
                rule_id: 101,
                slug: "unchanged_scope".into(),
                title: "Scoped files are still the baseline".into(),
                class: "V".into(),
                blocking: false,
                disposition: "new".into(),
                path,
                line: 1,
                message: "No scoped file differs from the baseline captured at begin_task.".into(),
                diagnostic: "A clean catalog is not evidence that the requirement was implemented.".into(),
                remediation: "Call patch_exact with path, search, replace, and expected_hash, then verify_slop.".into(),
                applicability: "applicable".into(),
            });
        }
        let run = latest_run(&receipts, &task, &tree);
        let suites = suite_checks(&self.root, &self.policy, &receipts, &task, &tree, &index)?;
        let changed_program = analysis.files.iter().any(|f| {
            matches!(
                f.change,
                ChangeKind::Added | ChangeKind::Modified | ChangeKind::Deleted
            ) && (f.is_test
                || matches!(
                    f.language.as_str(),
                    "html"
                        | "sql"
                        | "css"
                        | "terraform"
                        | "graphql"
                        | "protobuf"
                        | "docker"
                        | "regex"
                        | "bash"
                        | "zsh"
                        | "sh"
                        | "fish"
                        | "batch"
                        | "powershell"
                        | "wsdl"
                        | "xsd"
                        | "solidity"
                        | "julia"
                        | "clojure"
                        | "fsharp"
                )
                || crate::profiles::LANGUAGES
                    .iter()
                    .any(|p| p.language == f.language))
        });
        let needs_run =
            requires_tests(&task, &self.policy) || changed_program && !self.policy.allow_zero_tests;
        if suites.failed {
            report.status = Status::Fail;
        } else if report.status == Status::Pass && !suites.missing.is_empty() {
            report.status = Status::Unverified;
        }
        let test_passed = run.and_then(|r| r.test_passed);
        let missing_tests = (needs_run || (run.is_some() && !self.policy.allow_zero_tests))
            && test_passed.unwrap_or_default() == 0;
        if run.is_some_and(|r| r.status == Status::Fail) {
            report.status = Status::Fail;
        } else if report.status == Status::Pass
            && (missing_tests || run.is_some_and(|r| r.status != Status::Pass))
        {
            report.status = Status::Unverified;
        }
        let behavior = behavior::gate(self, &task, &tree)?;
        let missing_behavior = behavior.is_none() && !self.policy.capabilities.is_empty();
        if missing_behavior && report.status == Status::Pass {
            report.status = Status::Unverified;
        }
        let (history, binding) = crate::review::update(
            &self.root,
            &task.id,
            &report,
            &analysis,
            scope.is_none(),
            &json!([
                missing_tests,
                suites.missing,
                analysis.native_unverified,
                run.map(|r| r.status.as_str())
            ]),
        )?;
        let mut receipt = evidence::bind(
            &task.id,
            if scope.is_some() {
                "partial_verify"
            } else {
                "verify"
            },
            report.status.clone(),
            &tree,
            &task.policy_hash,
            &["verify_slop".into()],
            "slopgate",
            true,
            &analysis
                .files
                .iter()
                .map(|f| f.path.clone())
                .collect::<Vec<_>>(),
            Some(report.status.exit_code()),
            0,
            None,
        );
        receipt.inputs.push(binding);
        receipt.inputs.extend(behavior);
        receipt.inputs.push(task_fingerprint(&task)?);
        if needs_run {
            receipt.inputs.push("tests_required".into());
        }
        receipt.inputs.extend(suites.ids);
        receipt.test_passed = test_passed;
        evidence::store(&self.root, &receipt)?;
        let shown = select_shown(&report.findings);
        let findings: Vec<_> = shown
            .iter()
            .map(|hit| {
                json!({
                    "id": hit.rule_id,
                    "blocking":hit.blocking,
                    "why": clip(&util::redact(&hit.message),144),
                    "source":crate::review::location(hit,&analysis),
                    "slug": hit.slug,
                    "path": hit.path,
                    "line": hit.line,
                    "fix": if self.commands_disabled() && hit.slug == "missing_behavioral_tests" {
                        "Behavioral test evidence missing. Report this limitation if tests are outside scope."
                    } else { clip(&hit.remediation, 160) },
                })
            })
            .collect();
        let next = if missing_behavior {
            if task.behavior_digest.is_none() {
                "Missing frozen baseline. Run capture_behavior on the original inputs."
            } else {
                "Run verify_behavior without a scope on this tree before verifying again."
            }
        } else if self
            .policy
            .acceptance_tests
            .iter()
            .any(|t| suites.missing.contains(&t.argv))
        {
            "Independent tests are missing or failed. Run check_acceptance after correcting the issue, then verify_slop."
        } else if history["stalled"] == true {
            "Stop. Same blockers after three checks. Address the first finding or report the missing evidence."
        } else if self.commands_disabled() && (missing_tests || !suites.missing.is_empty()) {
            "Test execution disabled. Report missing evidence. Do not retry verification until code or policy changes."
        } else if untouched {
            "No scoped file has changed. Call patch_exact with path, search, replace, and expected_hash, then verify_slop."
        } else if report.blocking == 0 && !suites.missing.is_empty() {
            "Run the listed missing or failed selections again with verify=true."
        } else if report.blocking == 0 && run.is_some_and(|r| r.status != Status::Pass) {
            "Fix the test failure, then rerun with verify=true."
        } else if report.blocking == 0 && missing_tests {
            "Run the affected test suite via run_smart with verify=true. Require a positive pass count."
        } else if scope.is_some() && report.status == Status::Pass {
            "Partial check only. Run verify_slop without scope before finishing."
        } else if report.status == Status::Pass {
            "Gate passed. Call finish_task now."
        } else if report.blocking > 0 {
            "Fix the listed blockers, then verify_slop."
        } else {
            "Resolve missing evidence or tools, then verify_slop."
        };
        let mut event = json!({"tool":"verify_slop","status":report.status.as_str(),"blocking":report.blocking,"next":next});
        if let Some(hit) = findings.first() {
            for key in ["slug", "path", "fix"] {
                event[key] = hit[key].clone();
            }
        }
        note_event(&self.root, event);
        let mut body = json!({
            "status": report.status.as_str(),
            "blocking": report.blocking,
            "rules_cached": cached,
            "review":history,
            "warnings": report.warnings,
            "risk": risk.level.as_str(),
            "task_id": task.id,
            "test_passed": test_passed,
            "test_log": run.and_then(|r|r.log_id.as_ref()),
            "unknown_count": report.unknown.len(),
            "unknown": report.unknown.iter().take(3).map(|item| item.slug.clone()).collect::<Vec<_>>(),
            "omitted_findings": report.findings.len().saturating_sub(findings.len()),
            "missing_suites": suites.missing,
            "missing_tools": analysis.native_unverified,
            "findings": findings,
            "evidence": receipt.id,
            "next": next,
        });
        util::publish_cache(
            &util::resolve_inside(&self.root, ".slopgate/current-findings.json")?,
            &serde_json::to_vec(
                &json!({"task_id":task.id,"tree":tree,"findings":findings,"ids":report.findings.iter().map(|f|format!("{}:{}",f.rule_id,f.path)).collect::<BTreeSet<_>>()}),
            )?,
        )?;
        if missing_tests
            && !self.commands_disabled()
            && suites.missing.is_empty()
            && task.required_suites.is_empty()
            && task.id != "adhoc"
        {
            let files = index::file_map(&index);
            let changed = files
                .keys()
                .chain(task.protected.keys())
                .filter(|p| files.get(*p) != task.protected.get(*p))
                .cloned()
                .collect::<BTreeSet<_>>();
            if !changed.is_empty() && changed.len() <= 32 {
                if let Some(hint) = crate::project::suggest(
                    &self.root,
                    &files,
                    &self.policy,
                    &changed.into_iter().collect::<Vec<_>>(),
                ) {
                    body["suggested_suite"] = hint;
                }
            }
        }
        if index.files.len() <= 20000
            && index.files.iter().map(|f| f.bytes).sum::<u64>() < 32 * 1024 * 1024
        {
            *self
                .verification_index
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(index);
        }
        Ok(body)
    }

    pub fn gc(&self) -> Result<Value> {
        let _lock = util::RepoLock::acquire(&self.root)?;
        self.collect_artifacts()
    }
    fn collect_artifacts(&self) -> Result<Value> {
        let mut pins = BTreeSet::new();
        if let Some(t) = optional_task(&self.root)? {
            pins.extend(t.protected.into_values());
            for receipt in evidence::for_task(&self.root, &t.id)? {
                pins.extend(receipt.log_id);
                for input in receipt.inputs {
                    pins.extend(
                        input
                            .split(':')
                            .filter(|s| s.starts_with("run-"))
                            .map(str::to_owned),
                    );
                }
            }
        }
        crate::logs::collect(&self.root, &self.policy, &pins)
    }
    pub fn finish(&self) -> Result<Value> {
        let _lock = util::RepoLock::acquire(&self.root)?;
        if self.root.join(".slopgate/batch.json").try_exists()? {
            return Err(SgError::fail(
                "batch_pending",
                "Recover the pending batch first.",
            ));
        }
        let task = load_task(&self.root)?;
        let index = if self.policy.component_suites.is_empty() {
            index::snapshot(&self.root, self.policy.max_file_bytes)?
        } else {
            index::refresh(&self.root, self.policy.max_file_bytes, Index::default())?
        };
        let tree = index::tree_hash(&index);
        let policy = Policy::load(&self.root)?.0.hash()?;
        let receipts = evidence::for_task(&self.root, &task.id)?;
        let stored = baseline::load(&self.root)?;
        if task.baseline_digest != sha256_hex(&serde_json::to_vec(&stored)?) {
            return Err(SgError::unverified("baseline", "Baseline content changed."));
        }
        let verify = receipts
            .iter()
            .rev()
            .find(|r| r.kind == "verify" && r.task_id == task.id)
            .filter(|r| {
                !r.invalidated
                    && r.tree_hash == tree
                    && r.policy_hash == policy
                    && task.policy_hash == policy
            });
        let Some(verify) = verify else {
            return Err(SgError::unverified(
                "no_evidence",
                "finish_task requires a fresh verify_slop receipt",
            ));
        };
        if verify.status != Status::Pass {
            return Err(SgError::fail(
                "not_accepted",
                format!("latest verify is {}", verify.status.as_str()),
            ));
        }
        if !self.policy.capabilities.is_empty()
            && !behavior::gate(self, &task, &tree)?.is_some_and(|b| verify.inputs.contains(&b))
        {
            return Err(SgError::unverified(
                "behavior",
                "Run full verify_behavior and verify_slop on the current tree.",
            ));
        }
        crate::review::confirm(&self.root, &task.id, &verify.inputs)?;
        if task.acceptance.is_empty() && self.policy.require_acceptance_evidence {
            return Err(SgError::fail(
                "acceptance",
                "acceptance criteria are required",
            ));
        }
        let run = latest_run(&receipts, &task, &tree);
        let suites = suite_checks(&self.root, &self.policy, &receipts, &task, &tree, &index)?;
        if suites.failed
            || !suites.missing.is_empty()
            || !verify.inputs.contains(&task_fingerprint(&task)?)
            || suites.ids.iter().any(|id| !verify.inputs.contains(id))
            || verify
                .inputs
                .iter()
                .filter(|s| s.starts_with("suite:"))
                .count()
                != suites.ids.len()
            || run.is_some_and(|r| {
                r.status != Status::Pass
                    || r.sequence > verify.sequence
                    || r.sequence == 0 && r.created_at > verify.created_at
            })
            || ((requires_tests(&task, &self.policy)
                || verify.inputs.iter().any(|s| s == "tests_required"))
                && (verify.test_passed.unwrap_or(0) == 0
                    || run.and_then(|r| r.test_passed) != verify.test_passed))
        {
            return Err(SgError::unverified(
                "tests",
                "Run tests and verify the current tree again.",
            ));
        }
        let ledger = json!({
            "schema": "slopgate.acceptance.v1",
            "task_id": task.id,
            "status": "PASS",
            "policy_hash": task.policy_hash,
            "evidence": verify.id,
            "acceptance": task.acceptance,
            "finished_at": util::rfc3339_now(),
        });
        util::write_json(
            &self.root.join(".slopgate").join("acceptance.json"),
            &ledger,
        )?;
        if !suites.accepted.is_empty() {
            let _ = crate::project::remember(
                &self.root,
                &index::file_map(&index),
                &self.policy,
                &suites.accepted,
            );
        }
        let mut ledger = ledger;
        ledger["gc"] = self
            .collect_artifacts()
            .unwrap_or_else(|e| json!({"warning":e.code}));
        Ok(ledger)
    }

    pub fn regenerate(&self) -> Result<Value> {
        if self.policy.regen_commands.is_empty() {
            return Ok(
                json!({"status": "UNVERIFIED", "reason": "no trusted regen command is configured"}),
            );
        }
        let mut ran = Vec::new();
        let mut status = "PASS";
        for argv in &self.policy.regen_commands {
            let before =
                index::tree_hash(&index::snapshot(&self.root, self.policy.max_file_bytes)?);
            let receipt = self.run_smart(
                argv.clone(),
                Some(self.policy.command_timeout_ms),
                false,
                false,
                true,
            )?;
            let after = index::tree_hash(&index::snapshot(&self.root, self.policy.max_file_bytes)?);
            ran.push(json!({"argv": argv, "status": receipt["status"],"log_id":receipt["id"], "drift": before != after}));
            if receipt["status"] != "PASS" {
                status = if receipt["status"] == "FAIL" {
                    "FAIL"
                } else {
                    "UNVERIFIED"
                };
                break;
            }
            if before != after {
                status = "UNVERIFIED";
            }
        }
        Ok(
            json!({"status": status, "commands": ran, "note": "Review generated changes. Repeat to prove stable output."}),
        )
    }

    pub fn curl_verify(&self, url: &str, expect_status: Option<u16>) -> Result<Value> {
        Ok(serde_json::to_value(crate::adapters::curl_verify(
            &self.policy,
            url,
            expect_status,
            None,
        )?)?)
    }

    // Both review entry points hold the repository lock while reading these inputs.
    fn review_inputs(&self) -> Result<(TaskFile, Baseline)> {
        if self.root.join(".slopgate/batch.json").try_exists()? {
            return Err(SgError::fail(
                "batch_pending",
                "Recover the pending batch first.",
            ));
        }
        let task = load_task(&self.root)?;
        if task.policy_hash != self.policy.hash()?
            || task.policy_hash != Policy::load(&self.root)?.0.hash()?
        {
            return Err(SgError::fail(
                "policy_changed",
                "Policy changed after begin_task.",
            ));
        }
        let baseline = checked_baseline(&self.root, &task)?;
        Ok((task, baseline))
    }

    pub fn probe(&self, kind: &str, target: &str) -> Result<Value> {
        match kind {
            "change_review" => self.change_review(target),
            "review_history" => self.review_history(),
            "diagnose" => {
                if target.len() > 16384 {
                    return Err(SgError::fail(
                        "args",
                        "Supply up to 16 KiB of redacted failure output.",
                    ));
                }
                Ok(crate::diagnosis::external(target))
            }
            "project" => {
                util::resolve_inside(&self.root, target)?;
                let files = index::file_map(&self.navigation()?.index);
                Ok(
                    json!({"supported_probes":crate::assist::supported(target),"layout":crate::project::knowledge(&self.root,&files),"suggested_suite":crate::project::suggest(&self.root,&files,&self.policy,&[target.to_string()]),"context":crate::context::read(&self.root,target)}),
                )
            }
            "auto" | "review" | "dependencies" | "unused" | "lifecycle" => crate::assist::probe(
                &self.root,
                target,
                self.policy.max_file_bytes,
                kind,
                &self.probe_cache,
            ),
            "research" => crate::docs::find(&self.root, &self.policy, target, None, None, false),
            "config" => crate::config::probe(&self.root, target, self.policy.max_file_bytes),
            "syntax" => crate::grammar::probe(&self.root, target, self.policy.max_file_bytes),
            "profile" => crate::profiles::describe(&self.root, target),
            "html" => crate::syntax::html(target),
            "sql" => crate::syntax::sql(target, None),
            "regex" => crate::syntax::regex(target, "", None),
            _ => crate::adapters::probe(&self.policy, kind, target),
        }
    }

    pub fn doctor(&self) -> Result<Value> {
        let git = util::git(&self.root, &["--version"])
            .map(|o| o.stdout.trim().to_string())
            .unwrap_or_else(|e| e.message);
        Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "git": git,
            "policy_source": self.origin.source,
            "policy_trusted": self.origin.trusted_location,
            "same_user_state": "Local evidence is integrity-checked but not tamper-proof against the same user.",
            "tools": crate::adapters::discover(),
            "adversarial": self.policy.adversarial,
            "shell": self.policy.shell_approved,
        }))
    }

    pub fn trace(&self, limit: u32) -> Result<Value> {
        let limit = limit.clamp(1, 20) as usize;
        let path = util::resolve_inside(&self.root, ".slopgate/trace.jsonl")?;
        let raw = if path.is_file() {
            String::from_utf8_lossy(&util::read_bytes_limited(&path, 1024 * 1024)?).into_owned()
        } else {
            String::new()
        };
        let mut events: Vec<Value> = raw
            .lines()
            .rev()
            .filter_map(|line| serde_json::from_str(line).ok())
            .take(limit)
            .collect();
        events.reverse();
        let task = optional_task(&self.root)?;
        let mut files = Vec::new();
        if let Some(task) = &task {
            let mut paths: Vec<String> = task.scope.clone();
            for path in task.owned.keys() {
                if !paths.contains(path) {
                    paths.push(path.clone());
                }
            }
            for rel in paths {
                let Ok(path) = util::resolve_inside(&self.root, &rel) else {
                    continue;
                };
                if !path.is_file() {
                    continue;
                }
                let Ok(bytes) = fs::read(&path) else {
                    continue;
                };
                let current = sha256_hex(&bytes);
                let state = if task.owned.get(&rel).map(String::as_str) == Some(current.as_str()) {
                    "owned"
                } else if task.protected.get(&rel).map(String::as_str) == Some(current.as_str()) {
                    "baseline"
                } else if task.protected.contains_key(&rel) || task.owned.contains_key(&rel) {
                    "user_edit"
                } else {
                    "untracked"
                };
                files.push(json!({"path": rel, "state": state, "hash": current}));
            }
        }
        let next = next_action(&events, &files);
        let status = events
            .last()
            .and_then(|event| event.get("status"))
            .and_then(|value| value.as_str())
            .unwrap_or("PASS");
        Ok(json!({
            "status": status,
            "task_id": task.as_ref().map(|item| item.id.clone()),
            "files": files,
            "events": events,
            "next": next,
        }))
    }
}

fn page_cursor(index: &Index, query: &str, cursor: Option<&str>) -> Result<(String, usize)> {
    let digest = sha256_hex(format!("{}:{query}", index::tree_hash(index)).as_bytes());
    let prefix = format!("v2:{}:", &digest[..16]);
    let start = if let Some(c) = cursor {
        c.strip_prefix(&prefix)
            .or_else(|| c.strip_prefix("v1:"))
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or_else(|| {
                SgError::fail(
                    "stale_cursor",
                    "Tree or query changed. Restart without the cursor.",
                )
            })?
    } else {
        0
    };
    Ok((prefix, start))
}
fn requirement_key(task: &TaskFile) -> Result<String> {
    Ok(format!(
        "requirements:{}",
        sha256_hex(&serde_json::to_vec(&(
            &task.requirements,
            &task.acceptance
        ))?)
    ))
}

fn validate_acceptance(
    policy: &Policy,
    task: &TaskFile,
    current: &BTreeMap<String, String>,
) -> Result<()> {
    let covered: BTreeSet<_> = policy
        .acceptance_tests
        .iter()
        .flat_map(|t| &t.requirements)
        .collect();
    if !policy.protected_policy
        || task.requirements.is_empty()
        || task.requirements.iter().collect::<BTreeSet<_>>() != covered
    {
        return Err(SgError::unverified("acceptance_coverage","Task requirements must match the external policy labels exactly. Supply all original requirements."));
    }
    for test in &policy.acceptance_tests {
        for (file, pin) in &test.files {
            if ![&task.protected, current]
                .iter()
                .all(|map| map.get(file).is_some_and(|h| h.eq_ignore_ascii_case(pin)))
            {
                return Err(SgError::unverified("acceptance_drift",format!("Missing or modified independent input {}. Restore the pinned file before testing.",util::redact(file))));
            }
        }
    }
    Ok(())
}

fn verify_acceptance_inputs(
    root: &Path,
    policy: &Policy,
    task: &TaskFile,
    index: &Index,
) -> Result<()> {
    let stored = baseline::load(root)?;
    if task.policy_hash != policy.hash()?
        || task.policy_hash != Policy::load(root)?.0.hash()?
        || task.baseline_digest != sha256_hex(&serde_json::to_vec(&stored)?)
        || !stored
            .preexisting_fingerprints
            .contains(&requirement_key(task)?)
    {
        return Err(SgError::unverified(
            "acceptance_drift",
            "Policy, baseline or original requirements changed. Begin a fresh task.",
        ));
    }
    validate_acceptance(policy, task, &index::file_map(index))
}

fn task_fingerprint(task: &TaskFile) -> Result<String> {
    let mut fixed = task.clone();
    fixed.owned.clear();
    Ok(format!("task:{}", sha256_hex(&serde_json::to_vec(&fixed)?)))
}

#[derive(Default)]
struct SuiteChecks {
    accepted: Vec<Vec<String>>,
    failed: bool,
    missing: Vec<Vec<String>>,
    ids: Vec<String>,
}

fn dependents(root: &Path, index: &Index) -> BTreeMap<String, Vec<String>> {
    let mut graph = Graph::default();
    graph::configure(&mut graph, root);
    for file in &index.files {
        graph.node(&file.path, "file", &file.language, false);
    }
    for file in &index.files {
        if let Some(parsed) = &file.parsed {
            graph::dependencies(&mut graph, &file.path, parsed);
        }
    }
    let mut incoming = BTreeMap::<String, Vec<String>>::new();
    for edge in graph.edges {
        if matches!(edge.kind, graph::EdgeKind::Import | graph::EdgeKind::Test) {
            incoming.entry(edge.to).or_default().push(edge.from);
        }
    }
    incoming
}

fn suite_checks(
    root: &Path,
    policy: &Policy,
    receipts: &[evidence::Receipt],
    task: &TaskFile,
    tree: &str,
    index: &Index,
) -> Result<SuiteChecks> {
    suite_checks_with_links(
        root,
        policy,
        receipts,
        task,
        tree,
        index,
        &std::cell::OnceCell::new(),
    )
}

// The map belongs to this index only. A change review also uses it for direct links.
fn suite_checks_with_links(
    root: &Path,
    policy: &Policy,
    receipts: &[evidence::Receipt],
    task: &TaskFile,
    tree: &str,
    index: &Index,
    incoming: &std::cell::OnceCell<BTreeMap<String, Vec<String>>>,
) -> Result<SuiteChecks> {
    let mut required_commands: BTreeSet<_> = task.required_suites.iter().collect();
    if !policy.acceptance_tests.is_empty() {
        verify_acceptance_inputs(root, policy, task, index)?;
        required_commands.extend(policy.acceptance_tests.iter().map(|t| &t.argv));
    }
    if !policy.component_suites.is_empty() {
        let files = index::file_map(index);
        let mut changed: BTreeSet<String> = files
            .keys()
            .chain(task.protected.keys())
            .filter(|p| files.get(*p) != task.protected.get(*p))
            .cloned()
            .collect();
        // Deleted nodes no longer have resolvable incoming edges.
        let conservative =
            task.original_dependents.is_none() && changed.iter().any(|p| !files.contains_key(p));
        if !conservative && !changed.is_empty() {
            let now = incoming.get_or_init(|| dependents(root, index));
            let mut pending: Vec<_> = changed.iter().cloned().collect();
            while let Some(file) = pending.pop() {
                for path in now
                    .get(&file)
                    .into_iter()
                    .chain(
                        task.original_dependents
                            .as_ref()
                            .and_then(|map| map.get(&file)),
                    )
                    .flatten()
                {
                    if changed.insert(path.to_owned()) {
                        pending.push(path.to_owned());
                    }
                }
            }
        }
        for (prefix, commands) in &policy.component_suites {
            if conservative
                || changed.iter().any(|p| {
                    #[cfg(windows)]
                    {
                        path_in_scope(&p.to_lowercase(), &[prefix.to_lowercase()])
                    }
                    #[cfg(not(windows))]
                    {
                        path_in_scope(p, std::slice::from_ref(prefix))
                    }
                })
            {
                required_commands.extend(commands);
            }
        }
    }
    let mut latest = BTreeMap::new();
    let mut failed_selections = BTreeSet::new();
    let mut result = SuiteChecks::default();
    let key = task_fingerprint(task)?;
    for r in receipts.iter().filter(|r| r.task_id == task.id) {
        if r.invalidation_reason.as_deref() == Some("digest mismatch") {
            return Err(SgError::fail(
                "evidence_tamper",
                "Invalid task evidence digest.",
            ));
        }
        // Older servers recorded compilation as a suite. Keep its receipt
        // for audit, but never treat it as a test or waive a required argv.
        if exec::compile_only(&r.command) {
            continue;
        }
        if r.kind == "test" && r.policy_hash == task.policy_hash {
            if r.status == Status::Fail {
                failed_selections.insert(&r.command);
            }
            if r.status == Status::Pass && r.test_passed.unwrap_or(0) > 0 {
                failed_selections.remove(&r.command);
            }
        }
        if r.kind == "test"
            && !r.invalidated
            && r.tree_hash == tree
            && r.policy_hash == task.policy_hash
        {
            latest.insert(&r.command, r);
        }
    }
    let mut contexts = BTreeMap::new();
    for (cmd, r) in &latest {
        let required = required_commands.contains(cmd);
        if !required
            && !failed_selections.contains(cmd)
            && r.status == Status::Unverified
            && r.exit == Some(5)
            && r.test_passed == Some(0)
        {
            continue;
        }
        let current = cmd.first().and_then(|program| {
            contexts
                .entry(program)
                .or_insert_with(|| exec::context_key(root, policy, program).ok())
                .as_ref()
        });
        let invalid = r.status != Status::Pass
            || policy.acceptance_tests.iter().any(|t| t.argv == **cmd)
                && !r.inputs.iter().any(|s| s == "independent:passed")
            || !current
                .is_some_and(|(binary, env)| binary == &r.toolchain && r.inputs.contains(env))
            || r.test_passed.unwrap_or(0) == 0
            || !crate::logs::verify_receipt(root, r)
            || !r.inputs.contains(&key)
            || task.required_suites.contains(cmd)
                && task.strict_repair
                && r.inputs.iter().filter(|s| s.starts_with("red:")).count() != 2;
        if invalid {
            result.failed |= r.status == Status::Fail;
            result.missing.push((*cmd).clone());
        } else {
            result.accepted.push((*cmd).clone());
            result.ids.push(format!("suite:{}", r.id));
        }
    }
    for cmd in failed_selections.into_iter().chain(required_commands) {
        if !latest.contains_key(cmd) {
            result.missing.push(cmd.clone());
        }
    }
    result.missing.sort();
    result.missing.dedup();
    Ok(result)
}

fn latest_run<'a>(
    receipts: &'a [evidence::Receipt],
    task: &TaskFile,
    tree: &str,
) -> Option<&'a evidence::Receipt> {
    receipts.iter().rev().find(|r| {
        r.kind == "test"
            && !exec::compile_only(&r.command)
            && r.task_id == task.id
            && r.tree_hash == tree
            && r.policy_hash == task.policy_hash
            && !r.invalidated
    })
}

fn requires_tests(task: &TaskFile, policy: &Policy) -> bool {
    !task.required_suites.is_empty()
        || !policy.allow_zero_tests
            && task.requirements.iter().chain(&task.acceptance).any(|r| {
                r.split(|c: char| !c.is_alphanumeric()).any(|w| {
                    matches!(
                        w.to_ascii_lowercase().as_str(),
                        "test" | "tests" | "testing" | "pytest" | "unittest"
                    )
                })
            })
}

fn files_still_baseline(files: &[Value]) -> bool {
    !files.is_empty() && files.iter().all(|file| file["state"] == "baseline")
}

fn scoped_files_unchanged(index: &Index, task: &TaskFile) -> bool {
    if task.id == "adhoc" {
        return false;
    }
    let current = index::file_map(index);
    current
        .iter()
        .filter(|(p, _)| path_in_scope(p, &task.scope))
        .eq(task
            .protected
            .iter()
            .filter(|(p, _)| path_in_scope(p, &task.scope)))
}

pub(crate) fn path_in_scope(path: &str, scopes: &[String]) -> bool {
    if scopes.is_empty() {
        return true;
    }
    let norm = path.replace('\\', "/");
    scopes.iter().any(|scope| {
        let scope = scope.replace('\\', "/");
        let scope = scope.trim_end_matches('/');
        scope == "." || norm == scope || norm.starts_with(&format!("{scope}/"))
    })
}

pub(crate) fn is_test_path(path: &str) -> bool {
    let norm = path.replace('\\', "/");
    let file = norm.rsplit('/').next().unwrap_or("");
    norm.split('/')
        .any(|s| matches!(s, "test" | "tests" | "__tests__" | "spec"))
        || [
            "_spec.rb",
            "_test.exs",
            "_test.dart",
            "Tests.cs",
            "Test.java",
            "Test.php",
            "Test.kt",
            "Tests.swift",
            ".Tests.ps1",
            "_test.lua",
            ".test.tsx",
        ]
        .iter()
        .any(|s| file.ends_with(s))
        || norm.contains("/tests/")
        || norm.contains(".test.")
        || norm.starts_with("tests/")
        || norm.contains(".spec.")
        || norm.ends_with("_test.go")
        || norm.ends_with("_test.py")
        || norm
            .rsplit('/')
            .next()
            .is_some_and(|n| n.starts_with("test_") && n.ends_with(".py"))
        || norm.ends_with("_test.rs")
}

pub(crate) fn clip(text: &str, max: usize) -> &str {
    let mut end = max.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn note_event(root: &Path, event: Value) {
    let Ok(path) = util::resolve_inside(root, ".slopgate/trace.jsonl") else {
        return;
    };
    let mut lines = if event["tool"] == "begin_task" {
        String::new()
    } else {
        util::read_bytes_limited(&path, 1024 * 1024)
            .ok()
            .and_then(|v| String::from_utf8(v).ok())
            .unwrap_or_default()
    };
    if !lines.is_empty() && !lines.ends_with('\n') {
        lines.push('\n');
    }
    lines.push_str(&serde_json::to_string(&event).unwrap_or_else(|_| "{}".into()));
    lines.push('\n');
    let kept: Vec<&str> = lines.lines().filter(|line| !line.is_empty()).collect();
    let start = kept.len().saturating_sub(40);
    // The last 40 trace messages are advisory. Receipts stay durable.
    let _ = util::publish_cache(&path, format!("{}\n", kept[start..].join("\n")).as_bytes());
}

fn next_action(events: &[Value], files: &[Value]) -> String {
    if let Some(file) = files.iter().find(|file| file["state"] == "user_edit") {
        let path = file["path"].as_str().unwrap_or("a scoped file");
        return format!("{path} changed outside patch_exact. Stop and reconcile that edit.");
    }
    if let Some(last) = events.last() {
        let tool = last["tool"].as_str().unwrap_or("");
        let status = last["status"].as_str().unwrap_or("");
        if tool == "patch_exact" && status == "FAIL" {
            return match last["code"].as_str().unwrap_or("") {
                "no_match" => "The search text was not in the file. Use replace_path for a whole-file patch, or copy the exact bytes.".into(),
                "user_edit" => "The file changed outside this task. Do not overwrite it.".into(),
                "hash_conflict" => "expected_hash is stale. Inspect the current range before retrying.".into(),
                "outside_scope" => "The patch target is outside the task scope.".into(),
                other => format!("Last patch failed with {other}. Change the edit before retrying."),
            };
        }
        if tool == "verify_slop" && last["blocking"] == 0 {
            if let Some(next) = last["next"].as_str() {
                return next.into();
            }
        }
        if tool == "verify_slop" && status == "FAIL" {
            let slug = last["slug"].as_str().unwrap_or("finding");
            let path = last["path"].as_str().unwrap_or("the change");
            let fix = last["fix"].as_str().unwrap_or("Fix the blocking finding.");
            return format!("{slug} on {path}. {fix}");
        }
        if files_still_baseline(files) {
            return "No scoped file has changed. Call patch_exact with path, search, replace, and expected_hash, then verify_slop.".into();
        }
        if tool == "verify_slop" && status == "PASS" {
            return "Verification passed. Stop.".into();
        }
    }
    if events.is_empty() {
        return "Call begin_task with a scope, then patch_exact, then verify_slop.".into();
    }
    "Call verify_slop.".into()
}

fn optional_task(root: &Path) -> Result<Option<TaskFile>> {
    match load_task(root) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.code == "no_task" => Ok(None),
        Err(e) => Err(e),
    }
}

fn load_task(root: &Path) -> Result<TaskFile> {
    let path = root.join(".slopgate").join("task.json");
    if !path.try_exists()? {
        return Err(SgError::unverified(
            "no_task",
            "begin_task has not been called",
        ));
    }
    let task: TaskFile = util::read_json(&path)?;
    if task.schema != 1
        || task.id.is_empty()
        || task.strict_repair && task.required_suites.is_empty()
    {
        return Err(SgError::fail("task_state", "Invalid task state"));
    }
    Ok(task)
}

fn current_tree_hash(root: &Path) -> Result<String> {
    let index = index::snapshot(root, 1_000_000)?;
    Ok(index::tree_hash(&index))
}

fn graph_from_index(root: &Path, index: &Index) -> Graph {
    let mut graph = Graph {
        schema: 1,
        ..Graph::default()
    };
    graph::configure(&mut graph, root);
    for file in &index.files {
        graph.node(&file.path, "file", &file.language, false);
    }
    for file in &index.files {
        if let Some(parsed) = &file.parsed {
            graph::add_file(&mut graph, &file.path, parsed);
        }
    }
    graph
}

fn checked_baseline(root: &Path, task: &TaskFile) -> Result<Baseline> {
    let stored = baseline::load(root)?;
    if stored.hashes != task.protected
        || task.baseline_digest != sha256_hex(&serde_json::to_vec(&stored)?)
    {
        return Err(SgError::unverified(
            "baseline",
            "Missing or inconsistent baseline. Begin a fresh task.",
        ));
    }
    Ok(stored)
}

fn baseline_test_counts(baseline: &Baseline) -> BTreeMap<&str, (usize, usize)> {
    baseline
        .preexisting_fingerprints
        .iter()
        .filter_map(|s| {
            let (counts, path) = s.strip_prefix("counts:")?.split_once(':')?;
            let (assertions, disabled) = counts.split_once(',')?;
            Some((path, (assertions.parse().ok()?, disabled.parse().ok()?)))
        })
        .collect()
}

fn build_analysis(
    root: &Path,
    task: &TaskFile,
    index: &Index,
    graph: &Graph,
    scopes: &[String],
    full: bool,
    layers: &[crate::policy::LayerRule],
) -> Result<Analysis> {
    let baseline = if task.id != "adhoc" {
        checked_baseline(root, task)?
    } else {
        Baseline {
            schema: 1,
            captured_at: String::new(),
            mode: task.mode.clone(),
            head: None,
            merge_base: None,
            base_ref: None,
            branch_files: vec![],
            files: vec![],
            worktrees: vec![],
            hashes: BTreeMap::new(),
            preexisting_fingerprints: vec![],
            notes: vec![],
        }
    };
    let mut files = Vec::new();
    let mut baseline_tests = Vec::new();
    let mut current_tests = Vec::new();
    let mut assertion_delta = 0;
    let mut disabled_added = false;
    let counts = baseline_test_counts(&baseline);
    for indexed in &index.files {
        if !scopes.is_empty()
            && !path_in_scope(&indexed.path, scopes)
            && !is_test_path(&indexed.path)
            && (!full
                || task.id == "adhoc"
                || baseline.hashes.get(&indexed.path) == Some(&indexed.hash))
        {
            continue;
        }
        let Some(parsed) = &indexed.parsed else {
            continue;
        };
        let bytes = fs::read(root.join(&indexed.path))?;
        if sha256_hex(&bytes) != indexed.hash {
            return Err(SgError::unverified(
                "tree_changed",
                "file changed during verification",
            ));
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let captured = !baseline.captured_at.is_empty() || !baseline.files.is_empty();
        let prior = baseline.hashes.get(&indexed.path);
        let listed = prior.is_some();
        let unchanged = listed && prior.map(String::as_str) == Some(indexed.hash.as_str());
        let change = if !captured || unchanged {
            ChangeKind::Preexisting
        } else if !listed {
            ChangeKind::Added
        } else {
            ChangeKind::Modified
        };
        let is_test = is_test_path(&indexed.path);
        if is_test {
            current_tests.extend(
                rules::discover_tests(&text)
                    .into_iter()
                    .map(|name| format!("{}:{name}", indexed.path)),
            );
            if !unchanged && captured {
                let (before, skipped) = counts
                    .get(indexed.path.as_str())
                    .copied()
                    .unwrap_or_default();
                if rules::assertion_count(&text) < before {
                    assertion_delta = -1;
                }
                disabled_added |= rules::disabled_count(&text) > skipped;
            }
        }
        files.push(FileFact {
            path: indexed.path.clone(),
            text,
            change,
            language: parsed.language.clone(),
            is_test,
            symbols: parsed.symbols.iter().map(|s| s.name.clone()).collect(),
        });
    }
    for path in baseline
        .hashes
        .keys()
        .filter(|p| full || is_test_path(p) || path_in_scope(p, scopes))
    {
        if index
            .files
            .binary_search_by(|f| f.path.cmp(path))
            .ok()
            .is_some_and(|i| index.files[i].parsed.is_some())
        {
            continue;
        }
        let is_test = is_test_path(path);
        files.push(FileFact {
            path: path.clone(),
            text: String::new(),
            change: ChangeKind::Deleted,
            language: parse::language_of(Path::new(path))
                .unwrap_or("text")
                .to_string(),
            is_test,
            symbols: Vec::new(),
        });
        if is_test {
            baseline_tests.push(format!("{path}:<file>"));
        }
    }
    for fingerprint in &baseline.preexisting_fingerprints {
        if let Some(name) = fingerprint.strip_prefix("test:") {
            baseline_tests.push(name.to_string());
        }
    }
    let mut prior_matches = BTreeMap::new();
    for key in baseline
        .preexisting_fingerprints
        .iter()
        .filter_map(|s| s.strip_prefix("match:"))
    {
        *prior_matches.entry(key.to_owned()).or_default() += 1;
    }
    // Keep primary findings on the requested repair even when a staged
    // replacement file sorts before its destination.
    if full && !scopes.is_empty() {
        files.sort_by_key(|file| !path_in_scope(&file.path, scopes));
    }
    let mut analysis = Analysis {
        files,
        prior_matches,
        requirements: task.requirements.clone(),
        acceptance: task.acceptance.clone(),
        baseline_tests,
        current_tests: current_tests.clone(),
        cycles: graph::cycles(graph)
            .into_iter()
            .map(|c| c.join("->"))
            .collect(),
        removed_public: vec![],
        evidence_passed: None,
        discovered_tests: current_tests.len() as u32,
        risk: "small".into(),
        loop_action: String::new(),
        layer_violation: false,
        assertion_delta,
        disabled_added,
        generated_drift: false,
        docs_drift: false,
        claimed_complete: false,
        native_unverified: vec![],
        legacy: false,
    };
    let changed: Vec<String> = analysis
        .files
        .iter()
        .filter(|file| matches!(file.change, ChangeKind::Added | ChangeKind::Modified))
        .map(|file| file.path.clone())
        .collect();
    let symbols: Vec<String> = analysis
        .files
        .iter()
        .filter(|file| matches!(file.change, ChangeKind::Added | ChangeKind::Modified))
        .flat_map(|file| file.symbols.clone())
        .collect();
    analysis.risk = risk::classify(&changed, &symbols).level.as_str().into();
    analysis.layer_violation = layer_violation(graph, layers, &changed);
    let mut missing = Vec::new();
    let mut checked = BTreeSet::new();
    for file in &analysis.files {
        if !matches!(file.change, ChangeKind::Added | ChangeKind::Modified)
            || !checked.insert(&file.language)
        {
            continue;
        }
        let native = crate::adapters::native_verify(root, &file.language);
        if !native.installed
            && crate::profiles::LANGUAGES.iter().any(|p| {
                p.language == file.language
                    && !p.runtime.is_empty()
                    && !matches!(
                        p.language,
                        "powershell" | "batch" | "sh" | "bash" | "zsh" | "fish"
                    )
            })
            && !missing.contains(&file.language)
        {
            missing.push(file.language.clone());
        }
    }
    analysis.native_unverified = missing;
    let _ = analysis.current_tests.len();
    Ok(analysis)
}

fn layer_violation(graph: &Graph, layers: &[crate::policy::LayerRule], changed: &[String]) -> bool {
    if changed.is_empty() {
        return false;
    }
    graph.edges.iter().any(|edge| {
        let touches = changed
            .iter()
            .any(|path| edge.from.contains(path) || edge.to.contains(path));
        touches
            && layers.iter().any(|rule| {
                edge.from.starts_with(&rule.from_prefix)
                    && rule
                        .forbid_prefixes
                        .iter()
                        .any(|prefix| edge.to.starts_with(prefix))
            })
    })
}

fn scan_fingerprints(root: &Path, baseline: &Baseline, scope: &[String]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for rel in baseline
        .hashes
        .keys()
        .filter(|rel| is_test_path(rel) || path_in_scope(rel, scope))
    {
        let path = util::resolve_inside(root, rel)?;
        let data = fs::read(&path)?;
        if sha256_hex(&data) != baseline.hashes[rel] {
            return Err(SgError::unverified(
                "tree_changed",
                "Baseline changed during capture",
            ));
        }
        let text = String::from_utf8_lossy(&data);
        let is_test = is_test_path(rel);
        if let Some(api) = crate::contracts::capture(rel, &text) {
            out.push(api);
        }
        out.extend(rules::prior_matches(
            rel,
            parse::language_of(&path).unwrap_or("text"),
            is_test,
            &text,
        ));
        if !is_test {
            continue;
        }
        out.push(format!(
            "counts:{},{}:{rel}",
            rules::assertion_count(&text),
            rules::disabled_count(&text)
        ));
        for name in rules::discover_tests(&text) {
            out.push(format!("test:{rel}:{name}"));
        }
    }
    Ok(out)
}

fn push_unique<'a>(
    shown: &mut Vec<&'a rules::Finding>,
    seen: &mut BTreeSet<String>,
    hit: &'a rules::Finding,
) {
    if shown.len() >= 6 {
        return;
    }
    if seen.insert(hit.path.clone()) {
        shown.push(hit);
    }
}

fn select_shown(findings: &[rules::Finding]) -> Vec<&rules::Finding> {
    let blocking: Vec<&rules::Finding> = findings.iter().filter(|hit| hit.blocking).collect();
    let mut source: Vec<&rules::Finding> = if blocking.is_empty() {
        findings.iter().collect()
    } else {
        let mut visible = blocking;
        visible.extend(
            findings
                .iter()
                .filter(|h| !h.blocking && h.slug == "contract_change"),
        );
        visible
    };
    source.sort_by_key(
        |hit| match (hit.blocking, hit.class.as_str(), hit.slug.as_str()) {
            (false, _, _) => 4,
            (_, "D", _) => 0,
            (_, _, "contract_change") => 1,
            (_, _, "missing_behavioral_tests") => 3,
            _ => 2,
        },
    );
    let mut shown = Vec::new();
    let mut seen = BTreeSet::new();
    for hit in source.iter().copied() {
        push_unique(&mut shown, &mut seen, hit);
    }
    // After showing one per path, fill remaining slots with distinct issues on the same paths.
    for hit in source {
        if shown.len() >= 6 {
            break;
        }
        if !shown
            .iter()
            .any(|h| h.path == hit.path && h.rule_id == hit.rule_id)
        {
            shown.push(hit);
        }
    }
    shown
}

pub fn requirement_catalog() -> Vec<(String, String)> {
    let mut rows = vec![
        (
            "SG-TRANS-001".into(),
            "JSON-RPC stdio MCP dual-era transport".into(),
        ),
        (
            "SG-BASE-001".into(),
            "Git baseline without destructive commands".into(),
        ),
        ("SG-PATCH-001".into(), "Exact guarded patch".into()),
        (
            "SG-EXEC-001".into(),
            "Allowlisted process broker with tree kill".into(),
        ),
        (
            "SG-EVID-001".into(),
            "Evidence ledger and exit codes".into(),
        ),
        ("SG-GRAPH-001".into(), "Transitive impact graph".into()),
        ("SG-DOCS-001".into(), "Version-aware docs retrieval".into()),
    ];
    rows.extend(
        rules::requirement_rows()
            .into_iter()
            .map(|(id, title, _)| (id, title)),
    );
    rows
}

/// One thousand generated files, four planted secrets, three dependents.
/// The checker is not given the planted paths. A FAIL receipt is correct while the secrets remain.
pub fn planted_repo() -> Result<Value> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|dur| dur.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("sg-yard-{}-{stamp}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let started = std::time::Instant::now();
    let files = write_yard(&root)?;
    let engine = Engine::open(root.clone())?;
    engine.begin(
        "rates",
        vec!["ship the rate helper".into()],
        vec!["the helper still returns its input".into()],
        vec![],
        "baseline",
        None,
    )?;
    for (rel, body) in [
        ("config/rates.env", "RATE_KEY=AKIABBBBCCCCDDDDEEEE\n"),
        (
            "scripts/rotate.ps1",
            "Write-Output ghp_abcdefghijklmnopqrst\n",
        ),
        ("deploy/app.yaml", "key: |\n  -----BEGIN PRIVATE KEY-----\n"),
    ] {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| SgError::internal("yard", err.to_string()))?;
        }
        fs::write(&path, body).map_err(|err| SgError::internal("yard", err.to_string()))?;
    }
    fs::write(
        root.join("src/area00/legacy.rs"),
        "pub fn legacy() -> &'static str { \"AKIAIOSFODNN7EXAMPLE\" }\n",
    )
    .map_err(|err| SgError::internal("yard", err.to_string()))?;
    let index = index::build(&engine.root, engine.policy.max_file_bytes)?;
    let graph = graph_from_index(&engine.root, &index);
    let task = load_task(&engine.root)?;
    let analysis = build_analysis(
        &engine.root,
        &task,
        &index,
        &graph,
        &[],
        true,
        &engine.policy.layer_rules,
    )?;
    let full = rules::evaluate(&analysis);
    let secret_paths: Vec<String> = full
        .findings
        .iter()
        .filter(|hit| hit.slug == "secrets")
        .map(|hit| hit.path.clone())
        .collect();
    let verify = engine.verify(None)?;
    let impact = engine.impact(&["src/area00/price.py".into()], "reverse", 4, None)?;
    let impact_text = impact.to_string();
    let dependents = ["scripts/invoice.ps1", "deploy/jobs.yaml", "package.json"];
    let impact_hits: Vec<&str> = dependents
        .iter()
        .copied()
        .filter(|path| impact_text.contains(path))
        .collect();
    let report = json!({
        "files": files,
        "indexed": index.files.len(),
        "duration_ms": started.elapsed().as_millis(),
        "secret_paths": secret_paths,
        "secrets_planted": 4,
        "impact_planted": dependents.len(),
        "impact_dependents": impact_hits,
        "verify_status": verify.get("status").cloned().unwrap_or(Value::Null),
        "verify_blocking": verify.get("blocking").cloned().unwrap_or(Value::Null),
        "verify_truncated": verify.get("truncated").cloned().unwrap_or(Value::Null),
        "verify_findings": verify.get("findings").cloned().unwrap_or(Value::Null),
        "gold_given_to_checker": false,
    });
    let dest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("dist");
    let _ = fs::create_dir_all(&dest);
    let _ = fs::write(dest.join("yard-after.json"), report.to_string());
    let _ = fs::remove_dir_all(&root);
    Ok(report)
}

fn write_yard(root: &Path) -> Result<usize> {
    let exts = [
        "py", "js", "rs", "go", "java", "cs", "c", "md", "json", "toml", "yml", "html", "ps1",
        "bat", "sh",
    ];
    let mut count = 0usize;
    for area in 0..25 {
        for item in 0..40 {
            let ext = exts[(area * 3 + item) % exts.len()];
            let rel = format!("src/area{area:02}/item{item:02}.{ext}");
            let path = root.join(&rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|err| SgError::internal("yard", err.to_string()))?;
            }
            fs::write(&path, yard_body(ext, area, item))
                .map_err(|err| SgError::internal("yard", err.to_string()))?;
            count += 1;
        }
    }
    let extras = [
        ("src/area00/price.py", "def price_cents(n):\n    return n\n"),
        (
            "scripts/invoice.ps1",
            "Write-Output \"run\"\npython src/area00/price.py\n",
        ),
        (
            "deploy/jobs.yaml",
            "job: rates\ncommand: python src/area00/price.py\n",
        ),
        (
            "package.json",
            "{\n  \"name\": \"rates-kit\",\n  \"private\": true,\n  \"dependencies\": {\n    \"left-pad\": \"1.0.0\"\n  },\n  \"scripts\": {\n    \"price\": \"python src/area00/price.py\"\n  }\n}\n",
        ),
        ("requirements.txt", "left-pad==1.0.0\n"),
        ("go.mod", "module example.com/rateskit\n\ngo 1.22\n"),
        (
            "Cargo.toml",
            "[package]\nname = \"rateskit\"\nversion = \"0.1.0\"\n",
        ),
    ];
    for (rel, body) in extras {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| SgError::internal("yard", err.to_string()))?;
        }
        fs::write(path, body).map_err(|err| SgError::internal("yard", err.to_string()))?;
        count += 1;
    }
    Ok(count)
}

fn yard_body(ext: &str, area: usize, item: usize) -> String {
    match ext {
        "py" => format!("def item_{area}_{item}(n):\n    return n + {item}\n"),
        "js" => format!("function item{area}{item}(n) {{ return n + {item}; }}\n"),
        "rs" => format!("pub fn item_{area}_{item}(n: i32) -> i32 {{ n + {item} }}\n"),
        "go" => format!("package main\nfunc item{area}{item}(n int) int {{ return n + {item} }}\n"),
        "java" => {
            format!("class Item{area}{item} {{\n    int item(int n) {{ return n + {item}; }}\n}}\n")
        }
        "cs" => {
            format!("class Item{area}{item} {{\n    int Item(int n) {{ return n + {item}; }}\n}}\n")
        }
        "c" => format!("int item_{area}_{item}(int n) {{ return n + {item}; }}\n"),
        "json" => format!("{{\"n\": {item}}}\n"),
        "toml" => format!("n = {item}\n"),
        "yml" => format!("n: {item}\n"),
        "html" => format!("<p>item {area}-{item}</p>\n"),
        "ps1" => format!("Write-Output {item}\n"),
        "bat" => format!("@echo {item}\n"),
        "sh" => format!("echo {item}\n"),
        _ => format!("item {area} {item}\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begin_and_verify_round_trip_on_a_tiny_repo() {
        let root = std::env::temp_dir().join(format!("sg-engine-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/lib.rs"), "pub fn ready() -> i32 { 1 }\n").unwrap();
        let engine = Engine::open(root.clone()).unwrap();
        let begun = engine
            .begin(
                "ready",
                vec!["returns 1".into()],
                vec!["unit".into()],
                vec!["src/".into()],
                "baseline",
                None,
            )
            .unwrap();
        assert!(begun["task_id"].as_str().unwrap().starts_with("task-"));
        let report = engine.verify(Some("src/")).unwrap();
        assert!(report["status"].as_str().is_some());
        let _ = fs::remove_dir_all(&root);
    }

    fn scratch(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("sg-{label}-{}-{nanos}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn owned_patch_can_be_replaced_and_a_user_edit_cannot() {
        let root = scratch("own");
        fs::write(root.join("a.txt"), "alpha\n").unwrap();
        let engine = Engine::open(root.clone()).unwrap();
        engine
            .begin(
                "edit",
                vec!["change a".into()],
                vec!["read a".into()],
                vec!["a.txt".into()],
                "baseline",
                None,
            )
            .unwrap();
        let hash = sha256_hex(&fs::read(root.join("a.txt")).unwrap());
        let first = engine
            .patch_exact("a.txt", "alpha", "beta", &hash, false, None)
            .unwrap();
        let again = engine
            .patch_exact(
                "a.txt",
                "beta",
                "gamma",
                first["after_hash"].as_str().unwrap(),
                false,
                None,
            )
            .unwrap();
        assert_eq!(fs::read_to_string(root.join("a.txt")).unwrap(), "gamma\n");
        fs::write(root.join("a.txt"), "outside\n").unwrap();
        let err = engine
            .patch_exact(
                "a.txt",
                "outside",
                "nope",
                again["after_hash"].as_str().unwrap(),
                false,
                None,
            )
            .unwrap_err();
        assert_eq!(err.code, "user_edit");
        let traced = engine.trace(8).unwrap();
        assert!(traced["next"]
            .as_str()
            .unwrap()
            .contains("outside patch_exact"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn replace_path_keeps_quotes_and_scope_ignores_notes() {
        let root = scratch("scope");
        let stub = "def cg(A, b, x, tol):\n    '''solve'''\n    raise NotImplementedError\n";
        fs::write(root.join("solution.py"), stub).unwrap();
        fs::write(root.join("notes.json"), "{\"note\": true}\n").unwrap();
        let engine = Engine::open(root.clone()).unwrap();
        engine
            .begin(
                "cg",
                vec!["solve".into()],
                vec!["numeric".into()],
                vec!["solution.py".into()],
                "baseline",
                None,
            )
            .unwrap();
        let body = "def cg(A, b, x, tol):\n    '''solve'''\n    return x\n";
        fs::write(root.join("next.py"), body).unwrap();
        let hash = sha256_hex(&fs::read(root.join("solution.py")).unwrap());
        engine
            .patch_exact("solution.py", "", "", &hash, false, Some("next.py"))
            .unwrap();
        assert_eq!(fs::read_to_string(root.join("solution.py")).unwrap(), body);
        let report = engine.verify(None).unwrap();
        let findings = report["findings"].to_string();
        assert!(!findings.contains("notes.json"));
        assert!(findings.contains("solution.py"));
        let traced = engine.trace(4).unwrap();
        assert!(traced["next"]
            .as_str()
            .unwrap()
            .contains("missing_behavioral_tests"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn trace_names_a_search_miss() {
        let root = scratch("miss");
        fs::write(root.join("a.txt"), "alpha\n").unwrap();
        let engine = Engine::open(root.clone()).unwrap();
        engine
            .begin(
                "miss",
                vec!["change a".into()],
                vec!["read a".into()],
                vec!["a.txt".into()],
                "baseline",
                None,
            )
            .unwrap();
        let hash = sha256_hex(&fs::read(root.join("a.txt")).unwrap());
        let err = engine
            .patch_exact("a.txt", "missing", "x", &hash, false, None)
            .unwrap_err();
        assert_eq!(err.code, "no_match");
        let traced = engine.trace(4).unwrap();
        assert!(traced["next"].as_str().unwrap().contains("replace_path"));
        let err = engine
            .patch_exact("a.txt", "missing", "x", &hash, false, None)
            .unwrap_err();
        assert_eq!(err.code, "no_match");
        let err = engine
            .patch_exact("a.txt", "missing", "x", &hash, false, None)
            .unwrap_err();
        assert_eq!(err.code, "repeat");
        assert!(err.message.contains("Stop"));
        let first = engine
            .inspect_details("a.txt", None, None, None, false)
            .unwrap();
        assert!(first["text"].is_string());
        let second = engine
            .inspect_details("a.txt", None, None, None, false)
            .unwrap();
        assert_eq!(second["expected_hash"], first["expected_hash"]);
        assert!(second["text"].is_null());
        let third = engine
            .inspect_details("a.txt", None, None, None, false)
            .unwrap();
        assert_eq!(third["status"], "UNVERIFIED");
        assert!(third["text"].is_null());
        assert!(third["next"].as_str().unwrap().contains("full=true"));
        let refreshed = engine
            .inspect_details("a.txt", None, None, None, true)
            .unwrap();
        assert_eq!(refreshed["text"], "alpha");
        let reopened = Engine::open(root.clone()).unwrap();
        assert_eq!(
            reopened
                .inspect_details("a.txt", None, None, None, false)
                .unwrap()["text"],
            "alpha"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn unchanged_scope_does_not_tell_the_model_to_stop() {
        let root = scratch("unchanged");
        fs::write(
            root.join("solution.py"),
            "def at(xs, i):\n    return xs[i]\n",
        )
        .unwrap();
        let engine = Engine::open(root.clone()).unwrap();
        engine
            .begin(
                "clamp",
                vec!["Inclusive end is a bug; clamp the index.".into()],
                vec!["at(['a'], 0)=='a'".into()],
                vec!["solution.py".into()],
                "baseline",
                None,
            )
            .unwrap();
        let report = engine.verify(None).unwrap();
        assert_eq!(report["status"], "UNVERIFIED");
        assert!(report["next"].as_str().unwrap().contains("patch_exact"));
        let traced = engine.trace(4).unwrap();
        let next = traced["next"].as_str().unwrap();
        assert!(next.contains("patch_exact"), "{next}");
        assert!(!next.contains("Stop"), "{next}");
        let hash = sha256_hex(&fs::read(root.join("solution.py")).unwrap());
        engine
            .patch_exact(
                "solution.py",
                "return xs[i]",
                "return xs[min(i, len(xs) - 1)]",
                &hash,
                false,
                None,
            )
            .unwrap();
        let again = engine.verify(None).unwrap();
        assert_ne!(again["status"], "UNVERIFIED");
        assert!(!again["findings"].to_string().contains("unchanged_scope"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn yard_of_1000_files_records_secret_and_impact_recall() {
        let report = super::planted_repo().unwrap();
        let files = report["files"].as_u64().unwrap();
        assert!(files >= 1000, "yard has {files} files");
        let secret_paths = report["secret_paths"].as_array().unwrap();
        let planted = [
            "config/rates.env",
            "scripts/rotate.ps1",
            "deploy/app.yaml",
            "src/area00/legacy.rs",
        ];
        for path in planted {
            assert!(
                secret_paths.iter().any(|hit| hit.as_str() == Some(path)),
                "missed secret in {path}: {secret_paths:?}"
            );
        }
        assert_eq!(secret_paths.len(), planted.len(), "{secret_paths:?}");
        let shown = report["verify_findings"].to_string();
        for path in planted {
            assert!(shown.contains(path), "verify hid {path}: {shown}");
        }
        assert!(report["verify_truncated"].is_null());
        let impact_hits = report["impact_dependents"].as_array().unwrap();
        for path in ["scripts/invoice.ps1", "deploy/jobs.yaml", "package.json"] {
            assert!(
                impact_hits.iter().any(|hit| hit.as_str() == Some(path)),
                "impact missed {path}: {impact_hits:?}"
            );
        }
        assert_eq!(report["gold_given_to_checker"], Value::Bool(false));
    }
}
