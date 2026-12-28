//! Read bounded project metadata. Never execute compiler commands or resolve external configs.
use crate::util;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn local(root: &Path, dir: &Path, name: &str) -> Option<String> {
    let mut normalized = PathBuf::new();
    for c in dir.join(name).components() {
        match c {
            std::path::Component::ParentDir => {
                if !normalized.pop() {
                    return None;
                }
            }
            _ => normalized.push(c),
        }
    }
    let base = root.to_str()?.trim_start_matches(r"\\?\");
    let rel = normalized
        .strip_prefix(root)
        .or_else(|_| normalized.strip_prefix(base))
        .ok()?;
    Some(rel.to_str()?.replace('\\', "/"))
}
fn compile(root: &Path, path: &str, data: &Value) -> Option<Value> {
    let mut matches = vec![];
    let mut headers = vec![];
    for row in data.as_array()? {
        let Some(file) = row["file"].as_str() else {
            continue;
        };
        let dir = root.join(row["directory"].as_str().unwrap_or("."));
        let Some(source) = local(root, &dir, file) else {
            continue;
        };
        let header = source != path;
        if header
            && !(path.ends_with(".h")
                && Path::new(path).file_stem() == Path::new(&source).file_stem())
        {
            continue;
        }
        let args: Vec<String> = if let Some(a) = row["arguments"].as_array() {
            a.iter()
                .map(|v| v.as_str().map(String::from))
                .collect::<Option<_>>()?
        } else {
            shlex::split(row["command"].as_str()?)?
        };
        let mut includes = vec![];
        let mut mode = None;
        let mut standard = None;
        let mut defines = 0;
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            if arg == "-x" {
                mode = Some(it.next()?.as_str());
            } else if let Some(v) = arg
                .strip_prefix("-std=")
                .or_else(|| arg.strip_prefix("/std:"))
            {
                standard = Some(v)
            } else if arg.starts_with("-D") || arg.starts_with("/D") {
                defines += 1
            } else if let Some(v) = arg
                .strip_prefix("-I")
                .or_else(|| arg.strip_prefix("/I"))
                .or_else(|| arg.strip_prefix("-isystem"))
            {
                let v = if v.is_empty() { it.next()?.as_str() } else { v };
                if let Some(p) =
                    local(root, &dir, v).filter(|p| p.len() < 160 && includes.len() < 8)
                {
                    includes.push(util::redact(&p));
                }
            }
        }
        let language = match mode {
            Some("c++" | "c++-header") => "cpp",
            Some("c" | "c-header") => "c",
            Some(_) => return None,
            None if standard.is_some_and(|s| s.contains("++"))
                || source.ends_with(".cpp")
                || source.ends_with(".cc")
                || source.ends_with(".cxx") =>
            {
                "cpp"
            }
            None if source.ends_with(".c") || standard.is_some() => "c",
            _ => return None,
        };
        let standard = standard.filter(|v| {
            v.len() < 24
                && (v.starts_with('c') || v.starts_with("gnu"))
                && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '+')
        });
        let value = json!({"language":language,"standard":standard,"include_dirs":includes,"defines":defines,"inferred_header":header});
        if header {
            headers.push(value)
        } else {
            matches.push(value)
        }
    }
    let mut rows = if matches.is_empty() { headers } else { matches };
    rows.dedup();
    (rows.len() == 1).then(|| rows.remove(0))
}

pub fn read(root: &Path, path: &str) -> Option<Value> {
    let norm = path.replace('\\', "/");
    if norm
        .split('/')
        .any(|s| matches!(s.to_ascii_lowercase().as_str(), ".." | ".slopgate" | ".git"))
    {
        return None;
    }
    let path = norm.trim_start_matches("./");
    let ts = match Path::new(path).extension()?.to_str()? {
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" => true,
        "c" | "cpp" | "cc" | "h" | "hpp" | "cxx" => false,
        _ => return None,
    };
    let name = if ts {
        "tsconfig.json"
    } else {
        "compile_commands.json"
    };
    for dir in Path::new(path).ancestors().skip(1) {
        let rel = dir.join(name);
        let rel = rel.to_str()?.replace('\\', "/");
        let config = util::resolve_inside(root, &rel).ok()?;
        if !config.exists() {
            continue;
        }
        let mut result = json!({"partial":true,"config":rel});
        if let Ok(bytes) = util::read_bytes_limited(&config, if ts { 262144 } else { 4194304 }) {
            if ts {
                if let Ok(Some(data)) = jsonc_parser::parse_to_serde_value(
                    &String::from_utf8_lossy(&bytes),
                    &Default::default(),
                ) {
                    for k in [
                        "strict",
                        "jsx",
                        "target",
                        "module",
                        "moduleResolution",
                        "noEmit",
                        "allowJs",
                        "checkJs",
                        "strictNullChecks",
                        "noUncheckedIndexedAccess",
                    ] {
                        let v = &data["compilerOptions"][k];
                        if v.is_boolean()
                            || v.as_str().is_some_and(|s| {
                                s.len() < 40
                                    && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                            })
                        {
                            result[k] = v.clone();
                        }
                    }
                    result["inherits"] = json!(data.get("extends").is_some());
                }
            } else if let Some(row) = serde_json::from_slice(&bytes)
                .ok()
                .and_then(|data| compile(root, path, &data))
            {
                result.as_object_mut()?.extend(row.as_object()?.clone());
            }
        }
        return Some(result);
    }
    Some(json!({"partial":true,"config":null}))
}
