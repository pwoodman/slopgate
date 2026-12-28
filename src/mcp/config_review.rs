//! No network access or process launch. Never echo parser errors, keys or config values.
use super::*;
use crate::{util, Result};

fn credential(key: &str) -> bool {
    let key = key.to_ascii_lowercase().replace('-', "_");
    [
        "authorization",
        "token",
        "api_key",
        "apikey",
        "secret",
        "password",
        "passwd",
        "cookie",
        "private_key",
    ]
    .iter()
    .any(|k| key.contains(k))
}

fn literal(v: &Value) -> bool {
    let Some(s) = v.as_str() else { return false };
    let s = s.trim().strip_prefix("Bearer ").unwrap_or(s.trim());
    !s.is_empty() && !((s.starts_with("${") || s.starts_with("{env:")) && s.ends_with('}'))
}

fn pinned(tool: &str, package: &str) -> bool {
    if tool == "uvx" {
        return package.rsplit_once("==").is_some_and(|(name, v)| {
            !name.is_empty()
                && v.starts_with(|c: char| c.is_ascii_digit())
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b))
        });
    }
    package
        .rsplit_once('@')
        .is_some_and(|(name, v)| !name.is_empty() && semver::Version::parse(v).is_ok())
}

fn review(index: usize, item: &Value, findings: &mut Vec<Value>) {
    let mut warn = |kind: &str, advice: &str| {
        findings.push(json!({"server_index":index,"kind":kind,"advice":advice}));
    };
    if !item.is_object() {
        warn("invalid_entry", "Expected a server configuration object.");
        return;
    }
    for section in ["env", "headers", "http_headers"] {
        if item[section]
            .as_object()
            .is_some_and(|map| map.iter().any(|(key, v)| credential(key) && literal(v)))
        {
            warn("literal_credential","Use a secret reference supported by the client. Review credentials already committed.");
            break;
        }
    }
    if let Some(endpoint) = item["url"].as_str() {
        match url::Url::parse(endpoint) {
            Ok(url) => {
                let local = match url.host() {
                    Some(url::Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
                    Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                    Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                    None => false,
                };
                if url.scheme() == "http" && !local {
                    warn("remote_http", "Use HTTPS for a remote endpoint.");
                } else if !matches!(url.scheme(), "http" | "https") {
                    warn(
                        "unknown_transport",
                        "Confirm the URL scheme and transport policy.",
                    );
                }
                if url.password().is_some()
                    || !url.username().is_empty()
                    || url.query_pairs().any(|(k, _)| credential(&k))
                {
                    warn(
                        "credential_in_url",
                        "Keep authentication data out of the URL.",
                    );
                }
            }
            Err(_) => warn(
                "unresolved_endpoint",
                "Confirm the URL after client variable expansion.",
            ),
        }
    }
    let Some(command) = item["command"].as_str() else {
        if !item["url"].is_string() {
            warn("missing_transport", "Confirm the server command or URL.")
        }
        return;
    };
    let name = command
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let tool = name.trim_end_matches(".exe").trim_end_matches(".cmd");
    let args = item["args"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    if matches!(tool, "cmd" | "bash" | "sh" | "zsh" | "pwsh" | "powershell") {
        warn("shell_launcher","Prefer a direct executable and separate arguments. Review shell expansion and command origin.");
    }
    if matches!(tool, "npx" | "uvx") {
        let package = args.iter().copied().find(|s| !s.starts_with('-'));
        if package.is_none_or(|s| !pinned(tool, s)) {
            warn(
                "pin_unconfirmed",
                "Check installer flags and pin the package to an exact reviewed version.",
            );
        }
    }
    if matches!(tool, "docker" | "podman")
        && args
            .iter()
            .any(|a| *a == "--privileged" || a.contains("docker.sock"))
    {
        warn(
            "container_privileges",
            "Review host access. Use only the privileges and mounts needed by the server.",
        );
    }
}

pub(super) fn inspect(engine: &Engine, path: &str) -> Result<Value> {
    if path.replace('\\', "/").split('/').any(|p| {
        matches!(
            p.trim_end_matches([' ', '.']).to_ascii_lowercase().as_str(),
            ".git" | ".slopgate"
        )
    }) {
        return Err(SgError::fail(
            "protected_path",
            "Choose a project configuration file.",
        ));
    }
    let file = util::resolve_inside(&engine.root, path)?;
    if !file.is_file() {
        return Err(SgError::fail(
            "target",
            "Expected a local configuration file.",
        ));
    }
    let data = util::read_bytes_limited(&file, engine.policy.max_file_bytes.min(524288))?;
    let invalid = || {
        SgError::unverified(
            "mcp_config",
            "Expected JSON, JSONC or TOML with mcpServers, servers or mcp_servers.",
        )
    };
    let text = std::str::from_utf8(&data)
        .map_err(|_| invalid())?
        .trim_start_matches('\u{feff}');
    let doc: Value = if file.extension().is_some_and(|e| e == "toml") {
        toml::from_str(text).map_err(|_| invalid())?
    } else {
        jsonc_parser::parse_to_serde_value(text, &Default::default())
            .ok()
            .flatten()
            .ok_or_else(invalid)?
    };
    let mut findings = vec![];
    let mut servers = vec![];
    for key in ["mcpServers", "servers", "mcp_servers"] {
        if let Some(map) = doc[key].as_object() {
            let mut sorted = map.iter().collect::<Vec<_>>();
            sorted.sort_by_key(|(name, _)| *name);
            servers.extend(sorted);
        }
    }
    if servers.is_empty() {
        return Err(invalid());
    }
    let total = servers.len();
    for (index, (_, item)) in servers.into_iter().take(128).enumerate() {
        review(index + 1, item, &mut findings);
    }
    let count = findings.len();
    findings.truncate(20);
    Ok(
        json!({"expected_hash":util::sha256_hex(&data),"servers":total,"reviewed":total.min(128),
        "findings":findings,"finding_count":count,"truncated":count>20||total>128,
        "gate_evidence":false,"scope":"Static hints only. Server indices start at one in sorted key order within mcpServers, servers, then mcp_servers. Values and names omitted. No package or runtime verification."}),
    )
}
