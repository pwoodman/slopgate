use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::error::{Result, SgError};

#[derive(Debug, Clone)]
pub struct HookPlan {
    pub host: String,
    pub path: PathBuf,
    pub enforceable: bool,
    pub note: String,
    pub next: Value,
}

pub fn plan(root: &Path, host: &str, uninstall: bool) -> Result<HookPlan> {
    let host_l = host.to_ascii_lowercase();
    let (rel, enforceable, note) = match host_l.as_str() {
        "cursor" => (".cursor/hooks.json", true, "Cursor command hooks are enforceable. Exit 2 denies; other non-zero codes fail open, so the wrapper maps SlopGate 1/2/3 to deny."),
        "claude" | "claude-code" => (".claude/settings.json", true, "Claude Code hooks are enforceable. The wrapper maps every non-pass SlopGate status to exit 2."),
        "opencode" => ("opencode.json", false, "OpenCode MCP registration is voluntary. This installer only adds the server entry and does not claim a lifecycle hook."),
        "cline" => (".clinerules/slopgate.md", false, "Cline has no verified mandatory lifecycle hook in this build. MCP remains voluntary."),
        "grok" | "grok-build" => (".cursor/hooks.json", true, "Grok Build follows Cursor hook files when the host loads project hooks. MCP alone is not enforcement."),
        "oh-my-pi" | "omp" => (".omp/hooks.json", false, "Oh My Pi hook enforcement was not verified against an installed client. The file is a dry-run adapter only."),
        other => return Err(SgError::fail("hook_host", format!("unknown host {other}"))),
    };
    let path = crate::util::resolve_inside(root, rel)?;
    let mut value = read_object(&path)?;
    for key in ["hooks", "mcp"] {
        if value.get(key).is_some_and(|v| !v.is_object()) {
            return Err(incompatible());
        }
    }
    if let Some(hooks) = value.get("hooks") {
        let key = if host_l.starts_with("claude") {
            "Stop"
        } else {
            "stop"
        };
        if hooks.get(key).is_some_and(|v| !v.is_array()) {
            return Err(incompatible());
        }
    }
    if host_l == "opencode"
        && value["mcp"]
            .get("slopgate")
            .is_some_and(|v| *v != opencode_entry())
    {
        return Err(incompatible());
    }
    if uninstall {
        remove_slopgate(&mut value, &host_l);
    } else {
        insert_slopgate(&mut value, &host_l)?;
    }
    Ok(HookPlan {
        host: host_l,
        path,
        enforceable,
        note: note.into(),
        next: value,
    })
}

fn incompatible() -> SgError {
    SgError::fail(
        "hook_config",
        "Existing configuration is malformed, incompatible or user-managed. Preserved original.",
    )
}

fn read_object(path: &Path) -> Result<Value> {
    if !path.try_exists()? {
        return Ok(json!({}));
    }
    let data = crate::util::read_bytes_limited(path, 2 * 1024 * 1024)?;
    let value: Value = serde_json::from_slice(&data).map_err(|_| incompatible())?;
    if !value.is_object() {
        return Err(incompatible());
    }
    Ok(value)
}

fn opencode_entry() -> Value {
    json!({"type":"local","command":[current_exe(),"serve"]})
}

pub fn apply(root: &Path, host: &str, uninstall: bool, dry_run: bool) -> Result<HookPlan> {
    let planned = plan(root, host, uninstall)?;
    let cursor = matches!(planned.host.as_str(), "cursor" | "grok" | "grok-build");
    let claude = matches!(planned.host.as_str(), "claude" | "claude-code");
    if dry_run {
        return Ok(planned);
    }
    if !(cursor || claude || planned.host == "opencode") {
        return Err(SgError::unverified(
            "hook_host",
            "Only a dry-run plan is available for this client.",
        ));
    }
    let mcp = if cursor {
        project_mcp(root, uninstall)?
    } else {
        None
    };
    if !uninstall && (cursor || claude) {
        write_wrapper(root)?;
    }
    if let Some((path, value)) = mcp {
        crate::util::atomic_write(&path, &serde_json::to_vec_pretty(&value)?)?;
    }
    if !uninstall || planned.path.is_file() {
        crate::util::atomic_write(&planned.path, &serde_json::to_vec_pretty(&planned.next)?)?;
    }
    Ok(planned)
}

fn wrapper_command() -> &'static str {
    if cfg!(windows) {
        "powershell.exe -NoProfile -NonInteractive -File .cursor/hooks/slopgate.ps1"
    } else {
        "sh .cursor/hooks/slopgate.sh"
    }
}

fn insert_slopgate(value: &mut Value, host: &str) -> Result<()> {
    match host {
        "cursor" | "grok" | "grok-build" => {
            if !value.is_object() {
                *value = json!({});
            }
            value
                .as_object_mut()
                .ok_or_else(incompatible)?
                .entry("version")
                .or_insert(json!(1));
            let hooks = value
                .as_object_mut()
                .ok_or_else(incompatible)?
                .entry("hooks")
                .or_insert_with(|| json!({}));
            let stop = hooks
                .as_object_mut()
                .ok_or_else(incompatible)?
                .entry("stop")
                .or_insert_with(|| json!([]));
            let entry = json!({"command": wrapper_command(), "id": "slopgate", "failClosed": true, "timeout": 120});
            push_unique(stop, entry);
        }
        "claude" | "claude-code" => {
            if !value.is_object() {
                *value = json!({});
            }
            let hooks = value
                .as_object_mut()
                .ok_or_else(incompatible)?
                .entry("hooks")
                .or_insert_with(|| json!({}));
            let stop = hooks
                .as_object_mut()
                .ok_or_else(incompatible)?
                .entry("Stop")
                .or_insert_with(|| json!([]));
            if !stop.is_array() {
                *stop = json!([]);
            }
            let group = json!({"hooks": [{"type": "command", "command": wrapper_command(), "id": "slopgate"}]});
            push_unique(stop, group);
        }
        "opencode" => {
            if !value.is_object() {
                *value = json!({});
            }
            let mcp = value
                .as_object_mut()
                .ok_or_else(incompatible)?
                .entry("mcp")
                .or_insert_with(|| json!({}));
            mcp["slopgate"] = opencode_entry();
        }
        _ => {
            if !value.is_object() {
                *value = json!({});
            }
            value["slopgate"] = json!({"note": "voluntary adapter", "command": "slopgate check"});
        }
    }
    Ok(())
}

fn remove_slopgate(value: &mut Value, host: &str) {
    if host == "opencode" {
        if let Some(mcp) = value.get_mut("mcp").and_then(|v| v.as_object_mut()) {
            mcp.remove("slopgate");
        }
        return;
    }
    let key = if host.starts_with("claude") {
        "Stop"
    } else {
        "stop"
    };
    if let Some(list) = value
        .get_mut("hooks")
        .and_then(|v| v.get_mut(key))
        .and_then(Value::as_array_mut)
    {
        list.retain_mut(|entry| {
            if owned_command(entry) {
                return false;
            }
            if let Some(group) = entry.get_mut("hooks").and_then(Value::as_array_mut) {
                let initial = group.len();
                group.retain(|hook| !owned_command(hook));
                if initial != 0 && group.is_empty() {
                    return false;
                }
            }
            true
        });
    }
}

fn owned_command(entry: &Value) -> bool {
    entry["id"] == "slopgate"
        && entry["command"].as_str().is_some_and(|command| {
            command == wrapper_command() || command == ".cursor/hooks/slopgate.ps1"
        })
}

fn push_unique(list: &mut Value, entry: Value) {
    let items = list.as_array_mut().expect("prevalidated hooks");
    if !items.iter().any(|v| {
        owned_command(v)
            || v["hooks"]
                .as_array()
                .is_some_and(|a| a.iter().any(owned_command))
    }) {
        items.push(entry);
    }
}

fn current_exe() -> String {
    std::env::current_exe()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| "slopgate".into())
}

fn project_mcp(root: &Path, uninstall: bool) -> Result<Option<(PathBuf, Value)>> {
    let path = crate::util::resolve_inside(root, ".cursor/mcp.json")?;
    if uninstall && !path.exists() {
        return Ok(None);
    }
    let mut data = read_object(&path)?;
    let servers = data
        .as_object_mut()
        .ok_or_else(incompatible)?
        .entry("mcpServers")
        .or_insert(json!({}))
        .as_object_mut()
        .ok_or_else(incompatible)?;
    let entry = json!({"command":current_exe(),"args":["serve"]});
    if servers.get("slopgate").is_some_and(|v| v != &entry) {
        return Err(incompatible());
    }
    if uninstall {
        if servers.remove("slopgate").is_none() {
            return Ok(None);
        }
    } else {
        servers.insert("slopgate".into(), entry);
    }
    Ok(Some((path, data)))
}

fn write_wrapper(root: &Path) -> Result<()> {
    let ps = crate::util::resolve_inside(root, ".cursor/hooks/slopgate.ps1")?;
    let shell = crate::util::resolve_inside(root, ".cursor/hooks/slopgate.sh")?;
    let exe = current_exe().replace('\'', "''");
    let ps1 = format!(
        r#"$ErrorActionPreference = "Stop"
$exe = '{exe}'
$raw = & $exe check --json
$code = $LASTEXITCODE
if ($code -eq 0) {{
  Write-Output '{{"permission":"allow","agent_message":"SlopGate PASS"}}'
  exit 0
}}
$reason = if ($code -eq 2) {{ "UNVERIFIED" }} elseif ($code -eq 1) {{ "FAIL" }} else {{ "INTERNAL" }}
Write-Output ("{{`"permission`":`"deny`",`"agent_message`":`"SlopGate " + $reason + "`"}}")
exit 2
"#
    );
    let sh = r#"#!/bin/sh
__EXECUTABLE__ check --json >/dev/null 2>&1
code=$?
if [ "$code" -eq 0 ]; then
  printf '%s\n' '{"permission":"allow","agent_message":"SlopGate PASS"}'
  exit 0
fi
printf '%s\n' "{\"permission\":\"deny\",\"agent_message\":\"SlopGate exit $code\"}"
exit 2
"#;
    let quoted = format!("'{}'", current_exe().replace('\'', "'\\''"));
    let shell_text = sh.replace("__EXECUTABLE__", &quoted);
    let wrappers = [(ps, ps1), (shell, shell_text)];
    for (path, body) in &wrappers {
        if path.try_exists()? && fs::read(path)? != body.as_bytes() {
            return Err(incompatible());
        }
    }
    for (path, body) in wrappers {
        if !path.try_exists()? {
            crate::util::atomic_write(&path, body.as_bytes())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_existing_cursor_hooks_and_uninstalls_only_slopgate() {
        let root = std::env::temp_dir().join(format!("sg-hook-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(".cursor")).unwrap();
        fs::write(
            root.join(".cursor/hooks.json"),
            r#"{"version":1,"hooks":{"stop":[{"command":"other.ps1","id":"other"}]},"keep":true}"#,
        )
        .unwrap();
        let planned = plan(&root, "cursor", false).unwrap();
        assert_eq!(planned.next["keep"], true);
        assert!(planned.next["hooks"]["stop"]
            .to_string()
            .contains("other.ps1"));
        assert!(planned.next["hooks"]["stop"]
            .to_string()
            .contains("slopgate"));
        assert!(planned.enforceable);
        let removed = plan(&root, "cursor", true).unwrap();
        assert!(removed.next["hooks"]["stop"]
            .to_string()
            .contains("other.ps1"));
        assert!(!removed.next.to_string().contains("slopgate.ps1"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn grok_install_writes_the_wrapper_and_mcp_server() {
        let root = std::env::temp_dir().join(format!("sg-hook-grok-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let planned = apply(&root, "grok", false, false).unwrap();
        assert!(planned.enforceable);
        let wrapper = fs::read_to_string(root.join(".cursor/hooks/slopgate.ps1")).unwrap();
        assert!(wrapper.contains("check --json"));
        assert!(wrapper.contains("exit 2"));
        let mcp = fs::read_to_string(root.join(".cursor/mcp.json")).unwrap();
        assert!(mcp.contains("\"slopgate\""));
        assert!(mcp.contains("serve"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn malformed_files_and_user_hooks_are_preserved() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let hooks = root.join(".cursor/hooks.json");
        fs::create_dir(root.join(".cursor")).unwrap();
        for input in [
            "bad json",
            r#"{"hooks":[]}"#,
            r#"{"hooks":{"stop":"custom"}}"#,
        ] {
            fs::write(&hooks, input).unwrap();
            assert!(apply(root, "cursor", false, false).is_err());
            assert_eq!(fs::read_to_string(&hooks).unwrap(), input);
        }
        let custom =
            json!({"version":2,"hooks":{"stop":[{"command":"slopgate-audit","id":"other"}]}});
        fs::write(&hooks, custom.to_string()).unwrap();
        for _ in 0..2 {
            apply(root, "cursor", false, false).unwrap();
        }
        assert_eq!(
            read_object(&hooks).unwrap()["hooks"]["stop"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        apply(root, "cursor", true, false).unwrap();
        assert_eq!(read_object(&hooks).unwrap(), custom);
        assert!(
            read_object(&root.join(".cursor/mcp.json")).unwrap()["mcpServers"]["slopgate"]
                .is_null()
        );
    }

    #[test]
    fn cline_is_not_claimed_as_enforcement() {
        let root = std::env::temp_dir().join(format!("sg-hook-cline-{}", std::process::id()));
        let _ = fs::create_dir_all(&root);
        let planned = plan(&root, "cline", false).unwrap();
        assert!(!planned.enforceable);
        let _ = fs::remove_dir_all(&root);
    }
}
