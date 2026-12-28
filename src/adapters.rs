use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use crate::error::{Result, SgError};
use crate::policy::Policy;
use crate::util;

#[derive(Debug, Clone, Serialize)]
pub struct ToolStatus {
    pub name: String,
    pub installed: bool,
    pub version: Option<String>,
    pub capability: String,
}

pub fn discover() -> Vec<ToolStatus> {
    // Discovery is on the read path. Only an explicit execution may start a runtime.
    let mut names = std::collections::BTreeSet::from([
        "cargo",
        "rustc",
        "python",
        "ruff",
        "pytest",
        "node",
        "tsc",
        "go",
        "javac",
        "mvn",
        "dotnet",
        "gcc",
        "cmake",
        "ruby",
        "php",
        "shellcheck",
        "sqlite3",
        "bash",
        "pwsh",
        "powershell",
        "zsh",
        "fish",
        "cmd",
    ]);
    names.extend(
        crate::profiles::LANGUAGES
            .iter()
            .map(|p| p.runtime)
            .filter(|s| !s.is_empty()),
    );
    names
        .into_iter()
        .map(|name| {
            let installed = util::which_from_path(name).is_some();
            ToolStatus {
                name: name.into(),
                installed,
                version: None,
                capability: if installed { "detected" } else { "unavailable" }.into(),
            }
        })
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct NativeResult {
    pub language: String,
    pub status: String,
    pub installed: bool,
    pub command: Vec<String>,
    pub detail: String,
}

pub fn native_verify(root: &Path, language: &str) -> NativeResult {
    let profile = crate::profiles::describe(root, language).unwrap_or(serde_json::Value::Null);
    let installed = profile["installed"] == true;
    NativeResult {
        language: language.into(),
        status: "UNVERIFIED".into(),
        installed,
        command: serde_json::from_value(profile["suggested_argv"].clone()).unwrap_or_default(),
        detail: if installed {
            "Runtime detected. Check the manifest and run the appropriate suite."
        } else {
            "Runtime not detected."
        }
        .into(),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SqlStatement {
    pub kind: String,
    pub dialect: String,
    pub dialect_confidence: String,
    pub text: String,
    pub risk: Option<String>,
}

pub fn analyze_sql(sql: &str, dialect_hint: Option<&str>) -> Vec<SqlStatement> {
    let dialect = detect_dialect(sql, dialect_hint);
    crate::syntax::split(sql, &dialect)
        .into_iter()
        .map(|(statement, visible)| {
            let upper = visible
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_ascii_uppercase();
            let kind = if upper.contains("DROP ") || upper.contains("TRUNCATE ") {
                "destructive"
            } else if upper.starts_with("DELETE") || upper.starts_with("UPDATE") {
                "mutation"
            } else if upper.starts_with("SELECT") || upper.starts_with("WITH") {
                "query"
            } else if upper.starts_with("ALTER") || upper.starts_with("CREATE") {
                "ddl"
            } else {
                "other"
            };
            let risk = sql_risk(&upper);
            SqlStatement {
                kind: kind.into(),
                dialect: dialect.clone(),
                dialect_confidence: if dialect_hint.is_some() {
                    "high"
                } else {
                    "medium"
                }
                .into(),
                text: statement.trim().chars().take(400).collect(),
                risk,
            }
        })
        .collect()
}

fn detect_dialect(sql: &str, hint: Option<&str>) -> String {
    if let Some(hint) = hint {
        return hint.to_string();
    }
    let upper = sql.to_ascii_uppercase();
    if upper.contains("AUTO_INCREMENT") || upper.contains("ENGINE=INNODB") {
        "mysql".into()
    } else if upper.contains("NVARCHAR") || upper.contains("TOP ") {
        "sqlserver".into()
    } else if upper.contains("RETURNING") || upper.contains("SERIAL") || upper.contains("JSONB") {
        "postgres".into()
    } else if upper.contains("PRAGMA") || upper.contains("AUTOINCREMENT") {
        "sqlite".into()
    } else {
        "unknown".into()
    }
}

fn sql_risk(upper: &str) -> Option<String> {
    if upper.contains("DROP ")
        || upper.contains("TRUNCATE ")
        || (upper.starts_with("DELETE") && !upper.contains(" WHERE "))
        || (upper.starts_with("UPDATE") && !upper.contains(" WHERE "))
    {
        Some("destructive_or_unbounded".into())
    } else if upper.contains("ALLOW FILTERING") {
        Some("allow_filtering".into())
    } else if upper.contains("SELECT *") {
        Some("select_star_contextual".into())
    } else {
        None
    }
}

pub fn split_sql(sql: &str) -> Vec<String> {
    crate::syntax::split(sql, "generic")
        .into_iter()
        .map(|(raw, _)| raw)
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct HttpProbe {
    pub url: String,
    pub status: Option<u16>,
    pub matched: bool,
    pub soap_fault: bool,
    pub graphql_errors: bool,
    pub body_preview: String,
    pub verdict: String,
}

pub fn curl_verify(
    policy: &Policy,
    url: &str,
    expect_status: Option<u16>,
    body_contains: Option<&str>,
) -> Result<HttpProbe> {
    let parsed = url::Url::parse(url).map_err(|err| SgError::fail("url", err.to_string()))?;
    let host = parsed.host_str().unwrap_or("");
    let allowed = policy.http_allow.iter().any(|item| item == host)
        || (policy.allow_loopback_http && (host == "127.0.0.1" || host == "localhost"));
    if !allowed {
        return Err(SgError::fail(
            "http_allow",
            "target host is not in the approved probe list",
        ));
    }
    let fetched = crate::docs::fetch_probe(url, policy)?;
    let soap = fetched.body.contains("<Fault") || fetched.body.contains(":Fault");
    let graphql = fetched.body.contains("\"errors\"");
    let status = Some(fetched.status);
    let status_ok = match expect_status {
        Some(want) => status == Some(want),
        None => status.is_some_and(|code| (200..300).contains(&code)),
    };
    let body_ok = body_contains
        .map(|needle| fetched.body.contains(needle))
        .unwrap_or(true);
    let matched = status_ok && body_ok && !soap && !graphql;
    let preview = crate::util::redact(&crate::docs::extract_text(&fetched.body));
    Ok(HttpProbe {
        url: url.into(),
        status,
        matched,
        soap_fault: soap,
        graphql_errors: graphql,
        body_preview: preview,
        verdict: if soap || graphql || !matched {
            "FAIL"
        } else {
            "PASS"
        }
        .into(),
    })
}

pub fn browser_plan(url: &str) -> serde_json::Value {
    let installed = util::which_from_path("npx").is_some();
    serde_json::json!({
        "adapter": "playwright",
        "installed": installed,
        "status": "UNVERIFIED",
        "reason": "Browser execution is optional. A missing Playwright runtime is UNVERIFIED, not a pass. Visual aesthetics are not claimed.",
        "plan": {
            "url": url,
            "checks": ["route loads", "form submit persists", "loading and error states", "viewport 1280 and 390", "button name and image alt", "no console error on the happy path"],
        }
    })
}

pub fn probe(policy: &Policy, kind: &str, target: &str) -> Result<serde_json::Value> {
    match kind {
        "http" | "curl" => Ok(serde_json::to_value(curl_verify(
            policy,
            target,
            Some(200),
            None,
        )?)?),
        "sql" => Ok(serde_json::json!({"statements": analyze_sql(target, None)})),
        "browser" => Ok(browser_plan(target)),
        "tools" => Ok(serde_json::json!({"tools": discover()})),
        other => Err(SgError::fail(
            "probe",
            format!("unknown probe kind {other}"),
        )),
    }
}

pub fn run_native_sample(
    root: &Path,
    policy: &Policy,
    argv: &[String],
    timeout_ms: u64,
) -> Result<crate::exec::RunReceipt> {
    crate::exec::run(
        root,
        policy,
        &crate::exec::RunSpec {
            argv: argv.to_vec(),
            cwd: root.to_path_buf(),
            timeout: Duration::from_millis(timeout_ms),
            network: false,
            extra_env: vec![],
            max_output: policy.max_log_bytes,
            shell: false,
            hermetic: true,
            cancel: None,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_dialect_string_and_unbounded_delete() {
        let sql = "SELECT ';';\nDELETE FROM users;\n-- dialect hint\nCREATE TABLE t (id INT AUTO_INCREMENT);\n";
        let parts = analyze_sql(sql, None);
        assert!(parts.iter().any(|part| part.kind == "query"));
        assert!(parts
            .iter()
            .any(|part| part.risk.as_deref() == Some("destructive_or_unbounded")));
        assert!(parts.iter().any(|part| part.dialect == "mysql"));
        let select_star = analyze_sql("SELECT * FROM events LIMIT 10;", Some("postgres"));
        assert_eq!(
            select_star[0].risk.as_deref(),
            Some("select_star_contextual")
        );
        assert_eq!(select_star[0].dialect, "postgres");
    }

    #[test]
    fn missing_tool_is_unverified_not_pass() {
        let result = native_verify(Path::new("."), "php");
        if util::which_from_path("php").is_none() {
            assert_eq!(result.status, "UNVERIFIED");
        }
        assert_ne!(result.status, "PASS");
    }

    #[test]
    fn soap_fault_fails_even_with_success_markup() {
        let mut policy = Policy {
            allow_loopback_http: true,
            ..Policy::default()
        };
        policy.http_allow.push("127.0.0.1".into());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut sock, _)) = listener.accept() {
                use std::io::{Read, Write};
                let mut buf = [0u8; 512];
                let _ = sock.read(&mut buf);
                let body = "<Envelope><Fault><faultcode>soap:Client</faultcode></Fault></Envelope>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes());
            }
        });
        let probe = curl_verify(
            &policy,
            &format!("http://127.0.0.1:{port}/soap"),
            Some(200),
            None,
        )
        .unwrap();
        assert!(probe.soap_fault);
        assert_eq!(probe.status, Some(200));
        assert_eq!(probe.verdict, "FAIL");
    }

    #[test]
    fn probe_reports_a_non_success_status() {
        let mut policy = Policy {
            allow_loopback_http: true,
            ..Policy::default()
        };
        policy.http_allow.push("127.0.0.1".into());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut sock, _)) = listener.accept() {
                use std::io::{Read, Write};
                let mut buf = [0u8; 256];
                let _ = sock.read(&mut buf);
                let body = "missing";
                let resp = format!(
                    "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes());
            }
        });
        let probe = curl_verify(
            &policy,
            &format!("http://127.0.0.1:{port}/missing"),
            Some(404),
            None,
        )
        .unwrap();
        assert_eq!(probe.status, Some(404));
        assert!(probe.matched);
        assert_eq!(probe.verdict, "PASS");
    }
}
