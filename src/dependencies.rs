//! Offline manifest and lock checks. No installation, registry requests or hooks.
use crate::{
    error::{Result, SgError},
    util,
};
use serde_json::{json, Value};
use std::path::Path;

fn sibling(root: &Path, file: &Path, name: &str, limit: u64) -> Result<Option<String>> {
    let rel = util::relative_display(root, &file.with_file_name(name));
    let p = util::resolve_inside(root, &rel)?;
    if !p.try_exists()? {
        return Ok(None);
    }
    if !p.is_file() {
        return Err(invalid());
    }
    String::from_utf8(util::read_bytes_limited(&p, limit)?)
        .map(Some)
        .map_err(|_| SgError::unverified("lock", "Expected UTF-8"))
}

#[derive(Default)]
struct Report {
    direct: usize,
    total: usize,
    items: Vec<Value>,
    lock: Option<bool>,
    workspace: bool,
    workspace_lock_found: bool,
    ranges: usize,
    skipped: usize,
    edges: Vec<Value>,
    edges_seen: usize,
    limited: bool,
}
impl Report {
    fn edge(&mut self, parent: &str, child: &str) {
        self.edges_seen += 1;
        if self.edges.len() < 12 {
            let label = |s: &str| util::truncate_budget(&util::redact(s), 24).0;
            self.edges
                .push(json!({"from":label(parent),"to":label(child)}))
        }
    }
    fn flag(&mut self, name: &str, issue: &str) {
        self.total += 1;
        if self.items.len() < 8 {
            self.items.push(
                json!({"dependency":util::truncate_budget(&util::redact(name),24).0,"issue":issue}),
            );
        }
    }
}
fn invalid() -> SgError {
    SgError::unverified(
        "dependencies",
        "Malformed or unsupported manifest or lock format",
    )
}
fn exact(v: &str) -> bool {
    v.split('.').count() == 3
        && v.split('.')
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn npm_matches(req: &str, version: &str) -> Option<bool> {
    let v = semver::Version::parse(version).ok()?;
    let req = req.strip_prefix("workspace:").unwrap_or(req);
    let mut matched = false;
    for arm in req.split("||") {
        if let Some((lo, hi)) = arm.trim().split_once(" - ") {
            let low = semver::Version::parse(lo.trim()).ok()?;
            let high = semver::Version::parse(hi.trim()).ok()?;
            let pre_ok = v.pre.is_empty()
                || [&low, &high].iter().any(|r| {
                    !r.pre.is_empty() && (r.major, r.minor, r.patch) == (v.major, v.minor, v.patch)
                });
            matched |=
                pre_ok && !v.cmp_precedence(&low).is_lt() && !v.cmp_precedence(&high).is_gt();
            continue;
        }
        let mut ok = true;
        let mut found = false;
        let mut mentions_pre = false;
        for token in arm.split_whitespace() {
            found = true;
            if matches!(token, "*" | "X" | "x") {
                continue;
            }
            let bare = token.trim_start_matches(['<', '>', '=', '~', '^']);
            if token == bare
                && (bare.split('.').count() < 3
                    || bare.split('.').any(|s| matches!(s, "*" | "x" | "X")))
            {
                let fields: Vec<_> = bare.split('.').collect();
                if fields.len() > 3 {
                    return None;
                }
                let mut wildcard = false;
                for (part, actual) in fields.iter().zip([v.major, v.minor, v.patch]) {
                    if matches!(*part, "*" | "x" | "X") {
                        wildcard = true;
                        continue;
                    }
                    if wildcard
                        || !part.bytes().all(|b| b.is_ascii_digit())
                        || part.len() > 1 && part.starts_with('0')
                    {
                        return None;
                    }
                    ok &= part.parse::<u64>().ok()? == actual;
                }
                continue;
            }
            if (token.starts_with('^') || token.starts_with('~')) && bare.split('.').count() < 3 {
                ok &= semver::VersionReq::parse(token).ok()?.matches(&v);
                continue;
            }
            let reference = semver::Version::parse(bare).ok()?;
            mentions_pre |= !reference.pre.is_empty()
                && (reference.major, reference.minor, reference.patch)
                    == (v.major, v.minor, v.patch);
            if token == bare {
                ok &= v.cmp_precedence(&reference).is_eq();
            } else {
                let order = v.cmp_precedence(&reference);
                ok &= match &token[..token.len() - bare.len()] {
                    ">" => order.is_gt(),
                    "<" => order.is_lt(),
                    ">=" => !order.is_lt(),
                    "<=" => !order.is_gt(),
                    "=" => order.is_eq(),
                    "^" | "~" => semver::VersionReq::parse(token).ok()?.matches(&v),
                    _ => return None,
                };
            }
        }
        if !found {
            return None;
        }
        matched |= ok && (v.pre.is_empty() || mentions_pre);
    }
    Some(matched)
}

fn npm_entry<'a>(packages: &'a Value, base: &str, name: &str) -> Option<(String, &'a Value)> {
    let mut prefix = base;
    for _ in 0..32 {
        let path = if prefix.is_empty() {
            format!("node_modules/{name}")
        } else {
            format!("{prefix}/node_modules/{name}")
        };
        if let Some(entry) = packages.get(&path) {
            if entry["link"] == true {
                let resolved = entry["resolved"].as_str()?;
                return Some((resolved.to_owned(), packages.get(resolved)?));
            }
            return Some((path, entry));
        }
        if prefix.is_empty() {
            break;
        }
        prefix = prefix.rsplit_once("/node_modules/").map_or("", |p| p.0);
    }
    None
}

fn npm_graph(r: &mut Report, packages: &Value, mut queue: std::collections::VecDeque<String>) {
    let mut seen = std::collections::BTreeSet::new();
    while let Some(parent) = queue.pop_front() {
        if !seen.insert(parent.clone()) {
            continue;
        }
        if seen.len() > 256 {
            r.limited = true;
            break;
        }
        for (name, req) in packages[&parent]["dependencies"]
            .as_object()
            .into_iter()
            .flatten()
        {
            if r.edges_seen >= 512 {
                r.limited = true;
                return;
            }
            r.edge(&parent, name);
            let before = r.items.len();
            if let Some((path, entry)) = npm_entry(packages, &parent, name) {
                if let (Some(req), Some(version)) = (req.as_str(), entry["version"].as_str()) {
                    match npm_matches(req, version) {
                        Some(false) => {
                            r.ranges += 1;
                            r.flag(
                                name,
                                "Transitive version outside declared range. Check overrides.",
                            )
                        }
                        Some(true) => r.ranges += 1,
                        None => r.skipped += 1,
                    }
                } else {
                    r.skipped += 1;
                }
                queue.push_back(path);
            } else {
                r.flag(
                    name,
                    "Transitive dependency absent from lock. Check optional packages.",
                )
            }
            if let Some(item) = r.items.get_mut(before) {
                item["required_by"] = json!(util::truncate_budget(&util::redact(&parent), 48).0);
            }
        }
    }
}

pub fn check(root: &Path, file: &Path, source: &str, limit: u64) -> Result<Value> {
    let mut r = Report::default();
    let filename = file.file_name().and_then(|s| s.to_str()).unwrap_or("");
    match filename {
        "npm-audit.json" => {
            let doc: Value = serde_json::from_str(source).map_err(|_| invalid())?;
            if doc["auditReportVersion"] != 2 || doc.get("error").is_some() {
                return Err(invalid());
            }
            let mut findings = vec![];
            for (package, issue) in doc["vulnerabilities"].as_object().ok_or_else(invalid)? {
                let severity = issue["severity"].as_str().ok_or_else(invalid)?;
                let rank = ["critical", "high", "moderate", "low", "info"]
                    .iter()
                    .position(|s| *s == severity)
                    .ok_or_else(invalid)?;
                findings.push((
                    rank,
                    package,
                    severity,
                    issue["fixAvailable"] == true || issue["fixAvailable"].is_object(),
                ));
            }
            findings.sort_by_key(|x| x.0);
            let total = findings.len();
            if doc["metadata"]["vulnerabilities"]["total"].as_u64() != Some(total as u64) {
                return Err(invalid());
            }
            let items:Vec<_>=findings.into_iter().take(8).map(|(_,name,severity,fix)|json!({"dependency":util::truncate_budget(&util::redact(name),24).0,"severity":severity,"fix_reported":fix})).collect();
            return Ok(
                json!({"scope":"imported npm audit v2 only. Verify report freshness and project identity.","total":total,"items":items}),
            );
        }
        "package.json" | "manifest.json" => {
            let unity = filename == "manifest.json";
            let manifest: Value = serde_json::from_str(source).map_err(|_| invalid())?;
            if !manifest.is_object() || unity && !manifest["dependencies"].is_object() {
                return Err(invalid());
            }
            let lock_name = if unity {
                "packages-lock.json"
            } else {
                "package-lock.json"
            };
            let mut lock = sibling(root, file, lock_name, limit)?
                .map(|s| serde_json::from_str::<Value>(&s))
                .transpose()
                .map_err(|_| invalid())?;
            r.lock = Some(lock.is_some());
            let mut member = String::new();
            let mut queue = std::collections::VecDeque::new();
            if !unity && lock.is_none() && file.parent() != Some(root) {
                let dir = file.parent().ok_or_else(invalid)?;
                for base in dir
                    .ancestors()
                    .skip(1)
                    .take_while(|p| p.starts_with(root))
                    .take(32)
                {
                    if let Some(raw) = sibling(root, &base.join("package.json"), lock_name, limit)?
                    {
                        let candidate: Value = serde_json::from_str(&raw).map_err(|_| invalid())?;
                        let rel = util::relative_display(base, dir);
                        if candidate["packages"][&rel].is_object() {
                            member = rel;
                            lock = Some(candidate);
                            r.workspace = true;
                            break;
                        }
                    }
                }
            }
            r.workspace_lock_found = lock.is_some();
            let key = if unity { "dependencies" } else { "packages" };
            if let Some(data) = &lock {
                if !data[key].is_object() || !unity && !data[key][""].is_object() {
                    return Err(invalid());
                }
            } else {
                r.flag(
                    lock_name,
                    "No adjacent lock. Check workspace or alternate package manager.",
                )
            }
            for section in ["dependencies", "devDependencies"] {
                let Some(deps) = manifest.get(section) else {
                    continue;
                };
                for (name, spec) in deps.as_object().ok_or_else(invalid)? {
                    let v = spec.as_str().ok_or_else(invalid)?;
                    r.direct += 1;
                    if matches!(v, "*" | "" | "latest") {
                        r.flag(name, "Floating version")
                    }
                    if v.starts_with("http:") || v.starts_with("git:") {
                        r.flag(name, "Unencrypted source")
                    }
                    if let Some(data) = &lock {
                        let entry = if unity {
                            &data[key][name]
                        } else if let Some((path, entry)) = npm_entry(&data[key], &member, name) {
                            if v.starts_with("workspace:")
                                && path.split('/').any(|p| p == "node_modules")
                            {
                                r.flag(name, "Workspace dependency resolved to a registry package");
                            }
                            queue.push_back(path);
                            entry
                        } else {
                            &Value::Null
                        };
                        if !entry.is_object() {
                            r.flag(name, "Missing from lock")
                        } else if !unity && data[key][&member][section][name] != *spec {
                            r.flag(name, "Manifest and lock requirements differ")
                        } else if exact(v) && entry["version"] != v {
                            r.flag(name, "Exact version differs from lock")
                        } else if !unity && !exact(v) {
                            match entry["version"]
                                .as_str()
                                .and_then(|version| npm_matches(v, version))
                            {
                                Some(false) => {
                                    r.ranges += 1;
                                    r.flag(name, "Locked version outside declared range")
                                }
                                Some(true) => r.ranges += 1,
                                None => r.skipped += 1,
                            }
                        }
                    }
                }
            }
            if !unity {
                if let Some(data) = lock {
                    npm_graph(&mut r, &data[key], queue);
                }
            }
        }
        "Cargo.toml" => {
            let manifest = toml::from_str::<toml::Value>(source).map_err(|_| invalid())?;
            let mut lock = sibling(root, file, "Cargo.lock", limit)?
                .map(|s| toml::from_str::<toml::Value>(&s))
                .transpose()
                .map_err(|_| invalid())?;
            r.lock = Some(lock.is_some());
            let mut workspace = None;
            if file.parent() != Some(root) && lock.is_none() {
                if let Some(raw) = sibling(root, &root.join("Cargo.toml"), "Cargo.toml", limit)? {
                    let parent = toml::from_str::<toml::Value>(&raw).map_err(|_| invalid())?;
                    let dir = util::relative_display(root, file.parent().ok_or_else(invalid)?);
                    if let Some(ws) = parent.get("workspace") {
                        let matches = |field: &str| {
                            ws.get(field)
                                .and_then(|v| v.as_array())
                                .into_iter()
                                .flatten()
                                .filter_map(|v| v.as_str())
                                .any(|pat| {
                                    pat == dir
                                        || pat.strip_suffix("/*").is_some_and(|base| {
                                            dir.rsplit_once('/').is_some_and(|p| p.0 == base)
                                        })
                                })
                        };
                        if matches("members") && !matches("exclude") {
                            workspace = Some(ws.clone());
                            r.workspace = true;
                            lock = sibling(root, &root.join("Cargo.toml"), "Cargo.lock", limit)?
                                .map(|x| toml::from_str::<toml::Value>(&x))
                                .transpose()
                                .map_err(|_| invalid())?;
                        }
                    }
                }
            }
            r.workspace_lock_found = lock.is_some();
            let mut versions = std::collections::HashMap::<_, Vec<_>>::new();
            if let Some(data) = &lock {
                for pkg in data
                    .get("package")
                    .and_then(|x| x.as_array())
                    .ok_or_else(invalid)?
                {
                    let field = |k: &str| pkg.get(k).and_then(|x| x.as_str()).ok_or_else(invalid);
                    for child in pkg
                        .get("dependencies")
                        .and_then(|v| v.as_array())
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.as_str())
                    {
                        if r.edges_seen >= 512 {
                            r.limited = true;
                            break;
                        }
                        r.edge(
                            field("name")?,
                            child.split_whitespace().next().unwrap_or(""),
                        );
                    }
                    versions
                        .entry(field("name")?)
                        .or_default()
                        .push(field("version")?);
                }
            } else {
                r.flag(
                    "Cargo.lock",
                    "No adjacent lock. Check workspace root or library policy.",
                )
            }
            let declarations = ["dependencies", "build-dependencies", "dev-dependencies"]
                .into_iter()
                .filter_map(|section| manifest.get(section))
                .chain(
                    manifest
                        .get("workspace")
                        .and_then(|w| w.get("dependencies")),
                );
            for deps in declarations {
                for (alias, spec) in deps.as_table().ok_or_else(invalid)? {
                    r.direct += 1;
                    let spec = if spec.get("workspace").and_then(|v| v.as_bool()) == Some(true) {
                        let Some(inherited) = workspace
                            .as_ref()
                            .and_then(|v| v.get("dependencies"))
                            .and_then(|v| v.get(alias))
                        else {
                            r.flag(
                                alias,
                                "Workspace declaration unavailable. Check root Cargo.toml.",
                            );
                            continue;
                        };
                        inherited
                    } else {
                        spec
                    };
                    let name = spec
                        .get("package")
                        .and_then(|v| v.as_str())
                        .unwrap_or(alias);
                    let req = spec
                        .as_str()
                        .or_else(|| spec.get("version").and_then(|v| v.as_str()))
                        .unwrap_or("");
                    if req == "*" || spec.get("git").is_some() && spec.get("rev").is_none() {
                        r.flag(name, "Floating version or Git revision")
                    }
                    if lock.is_some() && spec.get("workspace").is_none() {
                        if let Some(all) = versions.get(name) {
                            if let Some(pin) = req
                                .strip_prefix('=')
                                .map(str::trim)
                                .filter(|s| semver::Version::parse(s).is_ok())
                            {
                                if !all.contains(&pin) {
                                    r.flag(name, "Exact version absent from lock")
                                }
                            } else if !req.is_empty() {
                                if let Ok(range) = semver::VersionReq::parse(req) {
                                    r.ranges += 1;
                                    if !all
                                        .iter()
                                        .filter_map(|v| semver::Version::parse(v).ok())
                                        .any(|v| range.matches(&v))
                                    {
                                        r.flag(name, "No locked version satisfies the Cargo range")
                                    }
                                } else {
                                    r.skipped += 1
                                }
                            }
                        } else {
                            r.flag(name, "Missing from lock")
                        }
                    }
                }
            }
        }
        "requirements.txt" => {
            for line in source
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.starts_with('#'))
            {
                let name = line
                    .split(|c: char| !c.is_ascii_alphanumeric() && !".-_".contains(c))
                    .next()
                    .unwrap_or_default();
                if line.starts_with('-')
                    || name.is_empty()
                    || line.contains("://")
                    || line.contains('@')
                {
                    r.flag("directive or URL", "Review separately");
                    continue;
                }
                r.direct += 1;
                let suffix = line[name.len()..]
                    .trim_start()
                    .split([';', '#'])
                    .next()
                    .unwrap_or("");
                if !suffix.starts_with("==") || suffix.contains('*') || suffix.trim() == "==" {
                    r.flag(name, "No exact pin")
                }
            }
        }
        _ => {
            return Err(SgError::unverified(
                "unsupported",
                "Choose package.json, Unity manifest.json, Cargo.toml or requirements.txt",
            ))
        }
    }
    Ok(
        json!({"scope":"Offline lock observations. No registry or advisory lookup.","workspace_lock":r.workspace && r.lock==Some(false) && r.workspace_lock_found,"ranges_checked":r.ranges,"ranges_unverified":r.skipped,"edges":r.edges,"edges_seen":r.edges_seen,"graph_limited":r.limited,"direct":r.direct,"adjacent_lock":r.lock,"total":r.total,"items":r.items}),
    )
}
