//! Advisory only. Never load a command from saved state or a project script.
use crate::{policy::Policy, util};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
type Files = BTreeMap<String, String>;
const MANIFESTS: &[&str] = &[
    "Cargo.toml",
    "pyproject.toml",
    "pytest.ini",
    "setup.py",
    "requirements.txt",
    "go.mod",
    "package.json",
    "pom.xml",
    "build.gradle",
    "mix.exs",
    "Gemfile",
    "phpunit.xml",
];
const LOCKS: &[&str] = &[
    "Cargo.lock",
    "go.sum",
    "go.work",
    "package-lock.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "uv.lock",
    "poetry.lock",
    "Pipfile.lock",
    "bun.lock",
];
fn key(files: &Files, policy: &Policy, argv: &[String]) -> Option<String> {
    let inputs: Vec<_> = files
        .iter()
        .filter(|(path, _)| {
            let name = path.rsplit('/').next().unwrap_or(path);
            MANIFESTS.contains(&name) || LOCKS.contains(&name)
        })
        .collect();
    Some(util::sha256_hex(
        &serde_json::to_vec(&(policy.hash().ok()?, inputs, argv)).ok()?,
    ))
}
pub fn remember(
    root: &Path,
    files: &Files,
    policy: &Policy,
    commands: &[Vec<String>],
) -> crate::Result<()> {
    let keys: BTreeSet<_> = commands
        .iter()
        .take(32)
        .filter_map(|a| key(files, policy, a))
        .collect();
    if !keys.is_empty() {
        util::write_json(
            &util::resolve_inside(root, ".slopgate/suite-hints.json")?,
            &keys,
        )?;
    }
    Ok(())
}
fn candidate(root: &Path, files: &Files, path: &str) -> Option<(String, Vec<String>)> {
    let normalized = path.replace('\\', "/");
    if normalized
        .split('/')
        .any(|s| matches!(s, ".." | ".git" | ".slopgate"))
    {
        return None;
    }
    let mut dir = normalized.trim_end_matches('/');
    loop {
        let base = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        let manifests: Vec<_> = MANIFESTS
            .iter()
            .filter(|m| files.contains_key(&format!("{base}{m}")))
            .copied()
            .collect();
        if !manifests.is_empty() {
            let mut choices = BTreeSet::new();
            for m in &manifests {
                let manifest = format!("{base}{m}");
                let mut args = match *m {
                    "Cargo.toml" => vec!["cargo", "test"],
                    "go.mod" if dir.is_empty() => vec!["go", "test", "-json", "-count=1", "./..."],
                    "package.json" => {
                        let raw = util::read_bytes_limited(
                            &util::resolve_inside(root, &manifest).ok()?,
                            262144,
                        )
                        .ok()?;
                        let data: Value = serde_json::from_slice(&raw).ok()?;
                        if !matches!(
                            data["scripts"]["test"].as_str(),
                            Some("node --test" | "node --test --test-reporter=tap")
                        ) {
                            return None;
                        }
                        vec!["node", "--test", "--test-reporter=tap"]
                    }
                    "pytest.ini" | "pyproject.toml" | "setup.py" | "requirements.txt" => {
                        let pytest = manifests.contains(&"pytest.ini")
                            || ["pyproject.toml", "requirements.txt"].iter().any(|name| {
                                util::resolve_inside(root, &format!("{base}{name}"))
                                    .ok()
                                    .and_then(|p| util::read_bytes_limited(&p, 262144).ok())
                                    .is_some_and(|b| {
                                        String::from_utf8_lossy(&b).lines().any(|l| {
                                            l.trim_start().starts_with("[tool.pytest")
                                                || l.trim_start().starts_with("pytest")
                                        })
                                    })
                            });
                        if !pytest {
                            return None;
                        }
                        vec!["python", "-m", "pytest", "-q"]
                    }
                    "mix.exs" if dir.is_empty() => vec!["mix", "test"],
                    "phpunit.xml" if dir.is_empty() => vec!["phpunit"],
                    _ => return None,
                }
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>();
                if *m == "Cargo.toml" {
                    if !dir.is_empty() {
                        args.extend(["--manifest-path".into(), manifest]);
                    }
                    if files.contains_key(&format!("{base}Cargo.lock"))
                        || files.contains_key("Cargo.lock")
                    {
                        args.push("--locked".into());
                    }
                } else if !dir.is_empty() {
                    if *m == "package.json" {
                        return None;
                    }
                    args.push(format!("./{dir}"));
                }
                choices.insert(args);
            }
            if choices.len() != 1 {
                return None;
            }
            return Some((format!("{base}{}", manifests[0]), choices.pop_first()?));
        }
        if dir.is_empty() {
            return None;
        }
        dir = dir.rsplit_once('/').map_or("", |v| v.0);
    }
}
pub fn suggest(root: &Path, files: &Files, policy: &Policy, paths: &[String]) -> Option<Value> {
    let mut routes: BTreeSet<_> = policy.required_suites.iter().collect();
    for (prefix, cmds) in &policy.component_suites {
        if paths
            .iter()
            .any(|p| crate::engine::path_in_scope(p, std::slice::from_ref(prefix)))
        {
            routes.extend(cmds);
        }
    }
    let (reason, args) = if !routes.is_empty() {
        if routes.len() != 1 {
            return None;
        }
        ("policy".to_string(), routes.pop_first()?.clone())
    } else {
        let default = [String::new()];
        let mut it = if paths.is_empty() {
            &default[..]
        } else {
            paths
        }
        .iter()
        .map(|p| candidate(root, files, p));
        let first = it.next()??;
        if !it.all(|x| x.as_ref() == Some(&first)) {
            return None;
        }
        first
    };
    if !policy.binaries.contains(args.first()?)
        || policy
            .allowed_commands
            .as_ref()
            .is_some_and(|c| !c.contains(&args))
        || crate::exec::test_runner(&args).is_none()
    {
        return None;
    }
    let digest = key(files, policy, &args)?;
    let prior = util::resolve_inside(root, ".slopgate/suite-hints.json")
        .ok()
        .and_then(|p| util::read_bytes_limited(&p, 4096).ok())
        .and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok())
        .is_some_and(|keys| keys.contains(&digest));
    Some(json!({"argv":args,"from":reason,"previously_accepted":prior}))
}

// Derived navigation hints only. Never read commands, prompts or policy from this cache.
#[derive(serde::Serialize, serde::Deserialize)]
struct Knowledge {
    entry_points: Vec<String>,
    manifests: Vec<String>,
    conventions: Vec<String>,
    digest: String,
    frameworks: Vec<String>,
    roots: Vec<String>,
    tests: Vec<String>,
    languages: Vec<(String, usize)>,
}
pub fn knowledge(root: &Path, files: &Files) -> Value {
    let markers = [
        "package.json",
        "project.godot",
        "ProjectSettings/ProjectVersion.txt",
        "pyproject.toml",
        "requirements.txt",
    ];
    let mut hash = sha2::Sha256::new();
    use sha2::Digest;
    hash.update(b"layout-v2");
    for path in files.keys() {
        hash.update(path.as_bytes());
        hash.update([0]);
    }
    for marker in markers {
        hash.update(marker.as_bytes());
        if let Some(bytes) = util::resolve_inside(root, marker)
            .ok()
            .and_then(|p| util::read_bytes_limited(&p, 262144).ok())
        {
            hash.update(util::sha256_hex(&bytes));
        }
    }
    let digest = format!("{:x}", hash.finalize());
    let path = util::resolve_inside(root, ".slopgate/project-layout.json").ok();
    let prior = path
        .as_ref()
        .and_then(|p| util::read_bytes_limited(p, 8192).ok())
        .and_then(|b| serde_json::from_slice::<Knowledge>(&b).ok())
        .filter(|k| k.digest == digest);
    let cached = prior.is_some();
    let info = prior.unwrap_or_else(|| {
        let mut counts = BTreeMap::new();
        let mut roots = BTreeSet::new();
        let mut tests = vec![];
        let mut entry_points = vec![];
        let mut manifests = vec![];
        let mut conventions = BTreeSet::new();
        for path in files.keys() {
            let file = path.rsplit('/').next().unwrap_or(path);
            if path.len() <= 120 {
                if manifests.len() < 6
                    && (MANIFESTS.contains(&file)
                        || matches!(
                            file,
                            "project.godot" | "manifest.json" | "ProjectVersion.txt"
                        ))
                {
                    manifests.push(util::redact(path));
                }
                if entry_points.len() < 6
                    && matches!(
                        file,
                        "main.rs"
                            | "main.py"
                            | "__main__.py"
                            | "main.go"
                            | "main.ts"
                            | "main.tsx"
                            | "main.js"
                            | "Program.cs"
                            | "project.godot"
                            | "page.tsx"
                            | "layout.tsx"
                    )
                {
                    entry_points.push(util::redact(path));
                }
            }
            if file.starts_with("test_") && file.ends_with(".py") {
                conventions.insert("test_*.py".to_string());
            }
            if file.ends_with("_test.go") {
                conventions.insert("*_test.go".to_string());
            }
            if file.ends_with("_test.py") {
                conventions.insert("*_test.py".to_string());
            }
            for pattern in [".spec.", ".test."] {
                if let Some((_, ext)) = file.rsplit_once(pattern) {
                    if matches!(ext, "js" | "jsx" | "ts" | "tsx") {
                        conventions.insert(format!("*{pattern}{ext}"));
                    }
                }
            }
            if let Some(lang) = crate::parse::language_of(Path::new(path)) {
                *counts.entry(lang.to_owned()).or_insert(0usize) += 1;
            }
            if let Some((dir, _)) = path.split_once('/') {
                if roots.len() < 8 && dir.len() <= 60 {
                    roots.insert(util::redact(dir));
                }
            }
            if tests.len() < 3 && crate::engine::is_test_path(path) && path.len() <= 120 {
                tests.push(util::redact(path));
            }
        }
        let mut languages: Vec<_> = counts.into_iter().collect();
        languages.sort_by_key(|row| std::cmp::Reverse(row.1));
        languages.truncate(6);
        let info = Knowledge {
            entry_points,
            manifests,
            conventions: conventions.into_iter().take(6).collect(),
            digest,
            frameworks: crate::profiles::frameworks(root)
                .into_iter()
                .map(str::to_string)
                .collect(),
            roots: roots.into_iter().collect(),
            tests,
            languages,
        };
        if let Some(p) = path {
            let _ = util::write_json(&p, &info);
        }
        info
    });
    json!({"entry_points":info.entry_points,"manifests":info.manifests,"test_patterns":info.conventions,"cached":cached,"frameworks":info.frameworks,"roots":info.roots,"test_examples":info.tests,"languages":info.languages})
}
