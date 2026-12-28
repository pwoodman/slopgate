//! Project evidence for the requested documentation edition. Never run a package manager.
use super::local_file;
use crate::util;
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path};

#[derive(Default)]
pub(super) struct Resolution {
    pub version: Option<String>,
    pub evidence: Value,
    pub block: Option<&'static str>,
}

fn python_key(s: &str) -> String {
    s.to_ascii_lowercase()
        .replace(['_', '.'], "-")
        .split('-')
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn safe_version(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.starts_with(|c: char| c.is_ascii_digit())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+-_".contains(&b))
        && !s.contains("..")
}

pub(super) fn resolve(
    root: &Path,
    package: Option<&str>,
    explicit: Option<&str>,
    limit: u64,
) -> Resolution {
    let Some(pkg) = package.filter(|p| !p.is_empty() && p.len() <= 214) else {
        return Resolution {
            version: explicit.map(str::to_owned),
            ..Default::default()
        };
    };
    let file = |name| local_file(root, name, limit.min(2_097_152));
    let mut pins = BTreeSet::new();
    let mut origins = BTreeSet::new();
    let mut families = BTreeSet::new();
    let mut range = false;
    let mut pin = |source: &'static str, family: &'static str, v: &str| {
        if safe_version(v) {
            pins.insert(v.to_owned());
            origins.insert(source);
            families.insert(family);
        }
    };
    // Read structured records, never the next line after a partial name match.
    for (name, family) in [
        ("Cargo.lock", "cargo"),
        ("uv.lock", "python"),
        ("poetry.lock", "python"),
    ] {
        let Some(lock) = file(name).and_then(|s| toml::from_str::<toml::Value>(&s).ok()) else {
            continue;
        };
        for row in lock
            .get("package")
            .and_then(|p| p.as_array())
            .into_iter()
            .flatten()
        {
            let Some(n) = row.get("name").and_then(|p| p.as_str()) else {
                continue;
            };
            if (family == "cargo" && n == pkg)
                || (family == "python" && python_key(n) == python_key(pkg))
            {
                if let Some(v) = row.get("version").and_then(|x| x.as_str()) {
                    pin(name, family, v)
                }
            }
        }
    }
    for name in ["npm-shrinkwrap.json", "package-lock.json"] {
        if let Some(lock) = file(name).and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
            let key = format!("node_modules/{pkg}");
            let nested = format!("/{key}");
            if let Some(packages) = lock["packages"].as_object() {
                for (path, entry) in packages {
                    if path == &key || path.ends_with(&nested) {
                        if let Some(v) = entry["version"].as_str() {
                            pin(name, "npm", v);
                        }
                    }
                }
            } else if let Some(v) = lock["dependencies"][pkg]["version"].as_str() {
                pin(name, "npm", v);
            }
        }
    }
    if let Some(reqs) = file("requirements.txt") {
        for line in reqs.lines().map(str::trim).filter(|s| !s.starts_with('#')) {
            let line = line.split_once('#').map_or(line, |x| x.0).trim();
            if let Some((n, v)) = line.split_once("==") {
                if python_key(n.trim()) == python_key(pkg) && safe_version(v.trim()) {
                    pin("requirements.txt", "python", v.trim());
                }
            }
        }
    }
    let mut npm = false;
    if let Some(manifest) =
        file("package.json").and_then(|s| serde_json::from_str::<Value>(&s).ok())
    {
        for section in [
            "dependencies",
            "devDependencies",
            "optionalDependencies",
            "peerDependencies",
        ] {
            if let Some(v) = manifest[section][pkg].as_str() {
                npm = true;
                origins.insert("package.json");
                if semver::Version::parse(v).is_ok() {
                    pins.insert(v.to_owned());
                } else {
                    range = true;
                }
            }
        }
    }
    if npm {
        families.insert("npm");
    }
    let ambiguous = pins.len() > 1 || families.len() > 1;
    let different = explicit.is_some_and(|s| !pins.is_empty() && !pins.contains(s));
    let version = explicit.map(str::to_owned).or_else(|| {
        if ambiguous {
            None
        } else if pkg == "python" {
            Some("3".into())
        } else {
            pins.first().cloned()
        }
    });
    let builtin = matches!(
        pkg,
        "python" | "node" | "nodejs" | "mdn" | "godot" | "unity" | "three" | "three.js" | "go"
    );
    let block = if ambiguous && explicit.is_none() {
        Some("Several package versions or ecosystems matched. Specify the documentation version.")
    } else if !builtin && (families.contains("npm") || families.contains("python")) {
        Some("No approved remote provider for this dependency. Use local documentation or inspect its source.")
    } else {
        None
    };
    let status = if different {
        "explicit_mismatch"
    } else if explicit.is_some() {
        "explicit"
    } else if ambiguous {
        "ambiguous"
    } else if !pins.is_empty() {
        "project_pin"
    } else if range {
        "range_only"
    } else {
        "unverified"
    };
    let evidence = json!({"status":status,"sources":origins,"ecosystems":families,
        "pins":pins.iter().take(4).map(|v|util::redact(v)).collect::<Vec<_>>(),
        "more":pins.len().saturating_sub(4),"has_range":range,"installed_verified":false});
    Resolution {
        version,
        evidence,
        block,
    }
}
