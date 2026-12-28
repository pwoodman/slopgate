//! Offline configuration checks. No interpolation, network fetches or secret values in diagnostics.
use crate::{util, Result, SgError};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path};

fn problem(line: usize, code: &str) -> Value {
    json!({"line":line,"code":code})
}

fn keys(file: &Path, lang: &str, text: &str) -> Result<Vec<Value>> {
    let parser_lang = if lang == "jsonc" { "json" } else { lang };
    let analysis = crate::grammar::analyze(file, parser_lang, text)
        .filter(|a| a.complete)
        .ok_or_else(|| SgError::unverified("config", "Parsing exceeded resource budget"))?;
    if analysis.issue_count > 0 {
        return Ok(analysis
            .issues
            .iter()
            .map(|i| problem(i.line, "syntax"))
            .collect());
    }
    let mut parser = tree_sitter::Parser::new();
    let grammar = if lang == "yaml" {
        tree_sitter_yaml::LANGUAGE
    } else {
        tree_sitter_json::LANGUAGE
    };
    parser
        .set_language(&grammar.into())
        .map_err(|_| SgError::unverified("grammar", "Parser unavailable"))?;
    let tree = parser
        .parse(text, None)
        .ok_or_else(|| SgError::unverified("grammar", "No syntax tree"))?;
    let mut seen = BTreeSet::new();
    let mut issues = vec![];
    let mut cursor = tree.walk();
    loop {
        let n = cursor.node();
        if matches!(n.kind(), "pair" | "block_mapping_pair" | "flow_pair") {
            if let Some(key) = n.child_by_field_name("key") {
                let raw = &text[key.byte_range()];
                let normalized = serde_json::from_str::<String>(raw)
                    .unwrap_or_else(|_| raw.trim_matches('\'').into());
                if !seen.insert((n.parent().map(|p| p.id()), normalized)) {
                    issues.push(problem(key.start_position().row + 1, "duplicate_key"));
                }
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Ok(issues);
            }
        }
    }
}

fn assignments(lang: &str, text: &str) -> Vec<Value> {
    let mut section = String::new();
    let mut seen = BTreeSet::new();
    let mut issues = vec![];
    for (i, raw) in text.lines().enumerate() {
        let s = raw.trim();
        if s.is_empty() || s.starts_with('#') || lang == "ini" && s.starts_with(';') {
            continue;
        }
        if lang == "ini" && s.starts_with('[') && s.ends_with(']') {
            section = s.to_lowercase();
            continue;
        }
        let key = if lang == "ini" {
            s.split_once(['=', ':'])
                .map(|(k, _)| k.trim().to_lowercase())
        } else {
            s.strip_prefix("export ")
                .unwrap_or(s)
                .split_once('=')
                .map(|(k, _)| k.trim().to_string())
        };
        if let Some(key) = key.filter(|v| !v.is_empty()) {
            if !seen.insert((section.clone(), key)) {
                issues.push(problem(i + 1, "duplicate_key"));
            }
        } else {
            issues.push(problem(i + 1, "expected_assignment"));
        }
    }
    issues
}

pub fn probe(root: &Path, target: &str, limit: u64) -> Result<Value> {
    if target
        .replace('\\', "/")
        .split('/')
        .any(|s| matches!(s.to_ascii_lowercase().as_str(), ".slopgate" | ".git"))
    {
        return Err(SgError::fail(
            "protected_path",
            "Select a project configuration file",
        ));
    }
    let path = util::resolve_inside(root, target)?;
    let data = util::read_bytes_limited(&path, limit.min(262144))?;
    let raw = std::str::from_utf8(&data)
        .map_err(|_| SgError::unverified("encoding", "Expected UTF-8"))?;
    let text = raw.trim_start_matches('\u{feff}');
    let lang = crate::parse::language_of(&path).unwrap_or_default();
    let mut issues = vec![];
    let mut checks = vec!["syntax"];
    match lang {
        "json" | "jsonc" | "yaml" => {
            checks.push("duplicate_mapping_keys");
            issues = keys(&path, lang, text)?;
            if lang == "json" {
                match serde_json::from_str::<Value>(text) {
                    Err(e) => issues.push(problem(e.line(), "invalid_json")),
                    Ok(doc) if doc.get("openapi").is_some() => {
                        checks.push("openapi_metadata");
                        if !doc["info"]["title"].is_string() || !doc["info"]["version"].is_string()
                        {
                            issues.push(problem(1, "missing_api_info"));
                        }
                    }
                    _ => {}
                }
            }
        }
        "toml" => {
            if let Err(e) = toml::from_str::<toml::Table>(text) {
                let line = e.span().map_or(1, |s| {
                    text.as_bytes()[..s.start.min(text.len())]
                        .iter()
                        .filter(|&&b| b == b'\n')
                        .count()
                        + 1
                });
                issues.push(problem(line, "invalid_toml"));
            }
        }
        "csv" => {
            checks = vec!["header", "row_width", "csv_records"];
            let mut reader = csv::Reader::from_reader(text.as_bytes());
            let valid = reader.headers().is_ok_and(|h| {
                !h.is_empty()
                    && h.iter().all(|k| !k.trim().is_empty())
                    && h.iter().collect::<BTreeSet<_>>().len() == h.len()
            });
            if !valid {
                issues.push(problem(1, "invalid_header"));
            }
            for (i, r) in reader.records().enumerate() {
                if let Err(e) = r {
                    issues.push(problem(
                        e.position().map_or(i + 2, |p| p.line() as usize),
                        "invalid_record",
                    ));
                }
            }
        }
        "xml" | "xsd" | "wsdl" => {
            checks = vec!["well_formed_xml", "dtd_disabled"];
            if let Err(e) = roxmltree::Document::parse_with_options(
                text,
                roxmltree::ParsingOptions {
                    allow_dtd: false,
                    nodes_limit: 50000,
                },
            ) {
                issues.push(problem(e.pos().row as usize, "invalid_or_disallowed_xml"));
            }
        }
        "ini" | "env" => {
            issues = assignments(lang, text);
            checks = vec!["assignments", "duplicate_keys"];
        }
        _ => {
            return Err(SgError::unverified(
                "config",
                "No supported local configuration parser for this file",
            ))
        }
    }
    Ok(
        json!({"status":if issues.is_empty(){"PASS"}else{"FAIL"},"format":lang,"checks":checks,
        "issues":issues.iter().take(5).collect::<Vec<_>>(),"omitted":issues.len().saturating_sub(5),
        "expected_hash":util::sha256_hex(&data),"consumer_status":"UNVERIFIED"}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn data_is_never_returned_and_malformed_input_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        for (file, invalid, valid) in [
            (
                "a.json",
                r#"{"key":"private","k\u0065y":2}"#,
                r#"{"key":"private","child":{"key":2}}"#,
            ),
            ("a.yaml", "x: private\nx: 2", "x: private\nchild:\n  x: 2"),
            ("a.toml", "x='private'\nx=2", "x='private'\n[y]\nx=2"),
            (
                "a.jsonc",
                "{\"x\":\"private\",\"x\":2}",
                "// comment\n{\"x\":2}",
            ),
            (
                "a.ini",
                "[test]\nx=private\nX=2",
                "[a]\nx=private\n[b]\nx=2",
            ),
            (
                "a.xml",
                "<!DOCTYPE r [<!ENTITY x 'private'>]><r>&x;</r>",
                "<r>private</r>",
            ),
            (
                ".env",
                "KEY=private\nKEY=other",
                "export KEY=private\nY=a=b",
            ),
            (
                "a.csv",
                "key,value\na,private,2",
                "key,value\na,\"private,2\"",
            ),
        ] {
            for (source, status) in [(invalid, "FAIL"), (valid, "PASS")] {
                std::fs::write(tmp.path().join(file), source).unwrap();
                let result = probe(tmp.path(), file, 8192).unwrap();
                assert_eq!(result["status"], status, "{file} {result}");
                assert!(!result.to_string().contains("private"));
            }
        }
    }
}
