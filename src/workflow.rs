//! Read-only, conservative workflow selection for OpenCode launchers.
use crate::{policy::Policy, Result};
use std::{fs, path::Path};

fn entries(dir: &Path) -> Option<Vec<(String, bool)>> {
    let mut rows = Vec::new();
    for item in fs::read_dir(dir).ok()? {
        let item = item.ok()?;
        let kind = item.file_type().ok()?;
        if rows.len() >= 32 || !(kind.is_file() || kind.is_dir()) {
            return None;
        }
        rows.push((item.file_name().into_string().ok()?, kind.is_dir()));
    }
    Some(rows)
}

fn select(root: &Path, approved: bool) -> Option<&'static str> {
    let rows = entries(root)?;
    if let [(name, false)] = rows.as_slice() {
        if !approved
            && !name.starts_with('.')
            && crate::parse::language_of(Path::new(name)).is_some()
            && !root
                .ancestors()
                .skip(1)
                .any(|dir| dir.join(".git").exists())
        {
            return Some("native");
        }
    }
    if !approved {
        return None;
    }
    let mut sources = 0;
    let mut tests = false;
    for (name, dir) in rows {
        match (name.as_str(), dir) {
            (".git" | ".slopgate" | "__pycache__" | ".pytest_cache" | ".venv", true)
            | (".gitignore" | "README.md" | "requirements.txt" | "LICENSE", false) => (),
            ("tests", true) => {
                for (name, sub) in entries(&root.join("tests"))? {
                    match (name.as_str(), sub) {
                        ("__pycache__", true) | ("__init__.py" | "conftest.py", false) => (),
                        (s, false) if s.ends_with(".py") && s.starts_with("test_") => tests = true,
                        _ => return None,
                    }
                }
            }
            (s, false) if s.ends_with(".py") && !s.starts_with("test_") => sources += 1,
            _ => return None,
        }
    }
    (tests && (1..=4).contains(&sources)).then_some("repair")
}

pub fn detect(root: &Path) -> Result<serde_json::Value> {
    let root = fs::canonicalize(root)?;
    let (policy, origin) = Policy::load(&root)?;
    let commands = policy.allowed_commands.as_deref().unwrap_or_default();
    let approved = origin.trusted_location
        && matches!(commands, [cmd] if
        cmd == &["python","-m","unittest","discover","-s","tests"] ||
        cmd == &["python","-m","pytest"] || cmd == &["python","-m","pytest","-q"]);
    let profile = if !commands.is_empty() && !approved {
        "general"
    } else {
        select(&root, approved).unwrap_or("general")
    };
    Ok(serde_json::json!({"profile":profile}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uncertain_or_mixed_projects_keep_general_discovery() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::write(root.join("module.py"), "").unwrap();
        assert_eq!(select(root, true), None);
        fs::create_dir(root.join("tests")).unwrap();
        fs::write(root.join("tests/test_math.py"), "").unwrap();
        assert_eq!(select(root, true), Some("repair"));
        assert_eq!(select(root, false), None);
        fs::write(root.join("other.go"), "").unwrap();
        assert_eq!(select(root, true), None);
    }
}
