use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Result, SgError};
use crate::parse::{self, ParseOut};
use crate::util::{self, sha256_hex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexedFile {
    pub path: String,
    pub hash: String,
    pub bytes: u64,
    pub language: String,
    pub tier: String,
    pub binary: bool,
    pub generated: bool,
    pub skipped: Option<String>,
    pub parsed: Option<ParseOut>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Index {
    pub schema: u32,
    pub files: Vec<IndexedFile>,
    pub omitted: Omitted,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct Omitted {
    pub binaries: u32,
    pub large: u32,
    pub ignored: u32,
    pub symlinks: u32,
    pub generated: u32,
}

// Change this when language identification or cached extraction changes.
const INDEX_SCHEMA: u32 = 6;

// Every verification reads all bytes. Reuse declarations only when path and content match.
pub(crate) fn refresh(root: &Path, max_file_bytes: u64, index: Index) -> Result<Index> {
    scan(root, max_file_bytes, Some(index))
}

pub fn build(root: &Path, max_file_bytes: u64) -> Result<Index> {
    let old = load(root).unwrap_or_default();
    let prior = (old.schema, tree_hash(&old));
    let next = scan(
        root,
        max_file_bytes,
        Some(if old.schema == INDEX_SCHEMA {
            old
        } else {
            Index::default()
        }),
    )?;
    if prior.0 != INDEX_SCHEMA || prior.1 != tree_hash(&next) {
        store(root, &next)?;
    }
    Ok(next)
}

/// Same inclusion and hashing rules as build, without parsing source or loading symbol metadata.
pub fn snapshot(root: &Path, max_file_bytes: u64) -> Result<Index> {
    scan(root, max_file_bytes, None)
}

fn scan(root: &Path, max_file_bytes: u64, previous: Option<Index>) -> Result<Index> {
    let mut index = Index {
        schema: INDEX_SCHEMA,
        files: Vec::new(),
        omitted: Omitted::default(),
    };
    let git = std::env::var_os("SLOPGATE_RESPECT_GITIGNORE").is_some_and(|x| x == "1");
    walk(root, max_file_bytes, previous.as_ref(), &mut index, git)?;
    index.files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(index)
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    schema: u32,
    omitted: Omitted,
    shards: Vec<String>,
}
pub fn store(root: &Path, index: &Index) -> Result<()> {
    let mut groups = std::collections::BTreeMap::<u8, Vec<&IndexedFile>>::new();
    for f in &index.files {
        let dir = f.path.rsplit_once('/').map_or("", |(p, _)| p);
        let bucket = dir
            .bytes()
            .fold(0u8, |h, b| h.wrapping_mul(31).wrapping_add(b));
        groups.entry(bucket).or_default().push(f);
    }
    let mut manifest = Manifest {
        schema: index.schema,
        omitted: index.omitted.clone(),
        shards: vec![],
    };
    for files in groups.values() {
        for part in files.chunks(1024) {
            let data = serde_json::to_vec(part)?;
            let id = sha256_hex(&data);
            let file = util::resolve_inside(root, &format!(".slopgate/index.v3/{id}"))?;
            if !file.is_file()
                || !util::read_bytes_limited(&file, data.len() as u64).is_ok_and(|b| b == data)
            {
                util::publish_cache(&file, &data)?;
            }
            manifest.shards.push(id);
        }
    }
    let path = util::resolve_inside(root, ".slopgate/index.v3/manifest.json")?;
    let old = util::read_json::<Manifest>(&path).ok();
    util::publish_cache(&path, &serde_json::to_vec(&manifest)?)?;
    if let Some(old) = old {
        for id in old.shards {
            if valid_id(&id) && !manifest.shards.contains(&id) {
                if let Ok(f) = util::resolve_inside(root, &format!(".slopgate/index.v3/{id}")) {
                    let _ = fs::remove_file(f);
                }
            }
        }
    }
    Ok(())
}
fn valid_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit())
}
pub fn load(root: &Path) -> Result<Index> {
    let path = util::resolve_inside(root, ".slopgate/index.v3/manifest.json")?;
    if !path.is_file() {
        return Ok(Index::default());
    }
    let m: Manifest = serde_json::from_slice(&util::read_bytes_limited(&path, 1024 * 1024)?)?;
    let mut index = Index {
        schema: m.schema,
        omitted: m.omitted,
        files: vec![],
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut budget = 512 * 1024 * 1024u64;
    for id in m.shards {
        if !valid_id(&id) || !seen.insert(id.clone()) {
            return Err(SgError::fail("cache_digest", "Invalid index manifest"));
        }
        let path = util::resolve_inside(root, &format!(".slopgate/index.v3/{id}"))?;
        let bytes = util::read_bytes_limited(&path, budget.min(32 * 1024 * 1024))?;
        budget = budget.saturating_sub(bytes.len() as u64);
        if sha256_hex(&bytes) != id {
            return Err(SgError::fail("cache_digest", "Invalid index shard"));
        }
        index
            .files
            .extend(serde_json::from_slice::<Vec<IndexedFile>>(&bytes)?);
    }
    index.files.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(index)
}
/// Fast path only for edits to existing regular files. Renames, ignore
/// changes, additions and removals require a new walk.
pub(crate) fn advisory(
    root: &Path,
    limit: u64,
    prior: &Index,
    paths: &std::collections::BTreeSet<std::path::PathBuf>,
) -> Option<Index> {
    let mut index = prior.clone();
    for path in paths {
        let rel = util::relative_display(root, path);
        if rel.ends_with("ignore")
            || !path.is_file()
            || util::resolve_inside(root, &rel).ok()?.as_path() != path
        {
            return None;
        }
        let i = index.files.binary_search_by(|f| f.path.cmp(&rel)).ok()?;
        let mut part = Index::default();
        scan_paths(
            std::slice::from_ref(path),
            root,
            limit,
            Some(prior),
            &mut part,
        )
        .ok()?;
        let f = part.files.pop()?;
        let old = &index.files[i];
        if f.generated != old.generated || f.skipped != old.skipped {
            return None;
        }
        index.files[i] = f;
    }
    Some(index)
}
fn walk(
    root: &Path,
    limit: u64,
    previous: Option<&Index>,
    index: &mut Index,
    git: bool,
) -> Result<()> {
    let ignored = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let counter = ignored.clone();
    let mut builder = ignore::WalkBuilder::new(root);
    builder
        .hidden(false)
        .follow_links(false)
        .parents(false)
        .git_global(false)
        .git_exclude(false)
        .require_git(false)
        .git_ignore(git)
        .ignore(git)
        .add_custom_ignore_filename(".slopgateignore")
        .filter_entry(move |entry| {
            let skip = entry.depth() > 0
                && !entry.path().ends_with("src/bin")
                && entry.file_type().is_some_and(|f| f.is_dir())
                && matches!(
                    entry.file_name().to_str(),
                    Some(
                        ".git"
                            | ".slopgate"
                            | "target"
                            | "build"
                            | "dist"
                            | "node_modules"
                            | "__pycache__"
                            | ".pytest_cache"
                            | ".venv"
                            | ".mypy_cache"
                            | ".ruff_cache"
                            | ".gradle"
                            | ".next"
                            | ".nuxt"
                            | "coverage"
                            | "bin"
                            | "obj"
                            | "Library"
                            | "Temp"
                            | "Packages"
                            | ".godot"
                            | "vendor"
                            | ".tox"
                            | ".terraform"
                            | ".cargo"
                            | ".cache"
                            | ".parcel-cache"
                            | ".svelte-kit"
                            | ".dart_tool"
                            | "DerivedData"
                            | "Pods"
                            | "__snapshots_cache__"
                    )
                );
            if skip {
                counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            !skip
        });
    let cancel = crate::mcp::cancellation();
    let mut paths = Vec::new();
    for entry in builder.build() {
        let entry = entry.map_err(|e| SgError::unverified("walk", e.to_string()))?;
        if entry.file_type().is_some_and(|f| f.is_dir()) {
            continue;
        }
        paths.push(entry.into_path());
        if paths.len().is_multiple_of(1000) {
            crate::mcp::progress(&format!("{} files found", paths.len()));
            if cancel
                .as_ref()
                .is_some_and(|f| f.load(std::sync::atomic::Ordering::Acquire))
            {
                return Err(SgError::unverified("cancelled", "Scan cancelled"));
            }
        }
    }
    // First reads can spend most of their time waiting on the filesystem.
    let cold = previous.is_some_and(|idx| idx.files.is_empty());
    let cores = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(16);
    let workers = (if cold { cores * 2 } else { cores }).min(paths.len() / 250 + 1);
    if workers == 1 {
        scan_paths(&paths, root, limit, previous, index)?;
    } else {
        std::thread::scope(|scope| -> Result<()> {
            let tasks: Vec<_> = paths
                .chunks(paths.len().div_ceil(workers))
                .map(|part| {
                    scope.spawn(move || -> Result<Index> {
                        let mut tmp = Index::default();
                        scan_paths(part, root, limit, previous, &mut tmp)?;
                        Ok(tmp)
                    })
                })
                .collect();
            for task in tasks {
                let mut tmp = task
                    .join()
                    .map_err(|_| SgError::unverified("scan_worker", "index worker failed"))??;
                index.files.append(&mut tmp.files);
                crate::mcp::progress(&format!("{} files indexed", index.files.len()));
                index.omitted.large += tmp.omitted.large;
                index.omitted.binaries += tmp.omitted.binaries;
                index.omitted.generated += tmp.omitted.generated;
                index.omitted.symlinks += tmp.omitted.symlinks;
            }
            Ok(())
        })?;
    }
    index.omitted.ignored = ignored.load(std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

fn scan_paths(
    paths: &[std::path::PathBuf],
    root: &Path,
    limit: u64,
    previous: Option<&Index>,
    index: &mut Index,
) -> Result<()> {
    for path in paths {
        let meta = fs::symlink_metadata(path)?;
        if util::is_link_metadata(&meta) {
            index.omitted.symlinks += 1;
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let rel = util::relative_display(root, path);
        if meta.len() > limit {
            index.omitted.large += 1;
            use sha2::{Digest, Sha256};
            let mut h = Sha256::new();
            std::io::copy(&mut fs::File::open(path)?, &mut h)?;
            let mut f = skipped(&rel, "large");
            f.bytes = meta.len();
            f.hash = format!("{:x}", h.finalize());
            index.files.push(f);
            continue;
        }
        use std::io::Read;
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        fs::File::open(path)?
            .take(limit.saturating_add(1))
            .read_to_end(&mut bytes)?;
        if meta.len() != bytes.len() as u64 {
            return Err(SgError::unverified("changed_during_scan", rel));
        }
        if util::looks_binary(&bytes) {
            index.omitted.binaries += 1;
            let mut f = skipped(&rel, "binary");
            f.bytes = meta.len();
            f.hash = sha256_hex(&bytes);
            index.files.push(f);
            continue;
        }
        let hash = sha256_hex(&bytes);
        let Some(previous) = previous else {
            let mut file = skipped(&rel, "hash_only");
            file.bytes = meta.len();
            file.hash = hash;
            index.files.push(file);
            continue;
        };
        if let Ok(i) = previous.files.binary_search_by(|file| file.path.cmp(&rel)) {
            let prior = &previous.files[i];
            if prior.hash == hash && prior.parsed.is_some() {
                index.omitted.generated += u32::from(prior.generated);
                index.files.push(prior.clone());
                continue;
            }
        }
        let generated = is_generated(&rel, &bytes);
        index.omitted.generated += u32::from(generated);
        let text = String::from_utf8_lossy(&bytes);
        let parsed = parse::extract(path, &text);
        index.files.push(IndexedFile {
            path: rel,
            hash,
            bytes: bytes.len() as u64,
            language: parsed.language.clone(),
            tier: parsed.tier.clone(),
            binary: false,
            generated,
            skipped: None,
            parsed: Some(parsed),
        });
    }
    Ok(())
}

fn skipped(path: &str, reason: &str) -> IndexedFile {
    IndexedFile {
        path: path.into(),
        hash: String::new(),
        bytes: 0,
        language: "binary".into(),
        tier: "none".into(),
        binary: reason == "binary",
        generated: false,
        skipped: Some(reason.into()),
        parsed: None,
    }
}

fn is_generated(rel: &str, bytes: &[u8]) -> bool {
    if rel.contains("/generated/") || rel.contains(".generated.") {
        return true;
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(400)]);
    head.contains("@generated") || head.contains("DO NOT EDIT") || head.contains("Code generated")
}

pub fn page(
    files: &[IndexedFile],
    cursor: u32,
    max_lines: u32,
) -> (&[IndexedFile], Option<u32>, u32) {
    let start = (cursor as usize).min(files.len());
    let end = (start + max_lines as usize).min(files.len());
    let next = if end < files.len() {
        Some(end as u32)
    } else {
        None
    };
    (
        &files[start..end],
        next,
        (files.len().saturating_sub(end)) as u32,
    )
}

pub fn tree_hash(index: &Index) -> String {
    let mut material = String::new();
    for file in &index.files {
        material.push_str(&format!("{}:", file.path.len()));
        material.push_str(&file.path);
        material.push('\n');
        material.push_str(&file.hash);
        material.push('\n');
    }
    sha256_hex(material.as_bytes())
}

pub fn file_map(index: &Index) -> std::collections::BTreeMap<String, String> {
    index
        .files
        .iter()
        .filter(|file| {
            !file.hash.is_empty() && matches!(file.skipped.as_deref(), Some("hash_only") | None)
        })
        .map(|file| (file.path.clone(), file.hash.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalidates_prior_header_classification() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("api.h"), "namespace sample {}").unwrap();
        let mut old = build(root, 1_000_000).unwrap();
        old.schema = INDEX_SCHEMA - 1;
        old.files[0].language = "c".into();
        store(root, &old).unwrap();
        let fresh = build(root, 1_000_000).unwrap();
        assert_eq!(fresh.files[0].language, "cpp");
        assert_eq!(load(root).unwrap().schema, INDEX_SCHEMA);
    }

    #[test]
    fn skips_ignored_binary_and_reuses_hash() {
        let root = std::env::temp_dir().join(format!("sg-index-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("node_modules")).unwrap();
        fs::write(root.join("src/lib.rs"), "pub fn answer() -> i32 { 42 }\n").unwrap();
        fs::write(root.join("node_modules/skip.js"), "module.exports = 1;\n").unwrap();
        fs::write(root.join(".gitignore"), "secret.txt\n").unwrap();
        fs::write(root.join("secret.txt"), "nope\n").unwrap();
        // Exercise the documented gitignore option in both states without
        // mutating the process environment of other tests.
        for respect in [false, true] {
            let mut scan = Index::default();
            walk(&root, 1_000_000, None, &mut scan, respect).unwrap();
            assert_eq!(scan.files.iter().any(|f| f.path == "secret.txt"), !respect);
        }
        fs::write(root.join(".slopgateignore"), "secret.txt\n").unwrap();
        fs::write(root.join("blob.bin"), [0u8, 1, 2, 3]).unwrap();
        let index = build(&root, 1_000_000).unwrap();
        assert!(index.files.iter().any(|file| file.path == "src/lib.rs"
            && file
                .parsed
                .as_ref()
                .unwrap()
                .symbols
                .iter()
                .any(|s| s.name == "answer")));
        assert!(index
            .files
            .iter()
            .all(|file| !file.path.contains("node_modules") && file.path != "secret.txt"));
        assert!(index.omitted.binaries >= 1);
        store(&root, &index).unwrap();
        let again = build(&root, 1_000_000).unwrap();
        assert_eq!(tree_hash(&index), tree_hash(&again));
        let (_page, next, omitted) = page(&again.files, 0, 1);
        assert!(next.is_some() || omitted == 0 || again.files.len() <= 1);
        let _ = fs::remove_dir_all(&root);
    }
}
