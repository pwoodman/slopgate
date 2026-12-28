//! Bounded, local analysis only. Native SQL execution requires separate evidence.
use crate::{adapters, util, Result, SgError};
use scraper::{Html, Selector};
use serde_json::{json, Value};
use sqlparser::{dialect::*, parser::Parser};
use std::collections::BTreeSet;

pub const DIALECTS: [&str; 10] = [
    "postgres",
    "sqlite",
    "mysql",
    "sqlserver",
    "mariadb",
    "oracle",
    "bigquery",
    "duckdb",
    "h2",
    "snowflake",
];

// Return original SQL and only the code tokens used for risk checks.
pub fn split(sql: &str, dialect: &str) -> Vec<(String, String)> {
    let mysql = matches!(dialect, "mysql" | "mariadb");
    let b = sql.as_bytes();
    let mut mask = b.to_vec();
    let mut i = 0;
    let mut from = 0;
    let mut delimiter = ";";
    let mut out = vec![];
    let emit = |a: usize, z: usize, m: &[u8], out: &mut Vec<(String, String)>| {
        let visible = String::from_utf8_lossy(&m[a..z]);
        if !visible.trim().is_empty() {
            out.push((sql[a..z].trim().to_string(), visible.into_owned()));
        }
    };
    while i < b.len() {
        let tail = &b[i..];
        if (i == 0 || b[i - 1] == b'\n') && (mysql || matches!(dialect, "sqlserver" | "oracle")) {
            let end = i + tail.iter().position(|&c| c == b'\n').unwrap_or(tail.len());
            let line = sql[i..end].trim();
            let directive = if mysql
                && line
                    .get(..10)
                    .is_some_and(|s| s.eq_ignore_ascii_case("delimiter "))
            {
                Some(line[10..].trim())
            } else {
                None
            };
            if directive.is_some()
                || dialect == "sqlserver" && line.eq_ignore_ascii_case("go")
                || dialect == "oracle" && line == "/"
            {
                emit(from, i, &mask, &mut out);
                if let Some(d) =
                    directive.filter(|d| !d.is_empty() && d.is_ascii() && d.len() <= 32)
                {
                    delimiter = d;
                }
                i = (end + 1).min(b.len());
                from = i;
                continue;
            }
        }
        if tail.starts_with(delimiter.as_bytes()) {
            emit(from, i, &mask, &mut out);
            i += delimiter.len();
            from = i;
            continue;
        }
        let start = i;
        if tail.starts_with(b"--") || (mysql && b[i] == b'#') {
            i += tail.iter().position(|&v| v == b'\n').unwrap_or(tail.len());
        } else if tail.starts_with(b"/*") {
            i += 2;
            let mut depth = 1;
            while i < b.len() && depth > 0 {
                if b[i..].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                } else if b[i..].starts_with(b"/*") {
                    depth += 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else if (matches!(b[i], b'\'' | b'"' | b'`')
            || b[i] == b'[' && matches!(dialect, "sqlserver" | "sqlite" | "generic"))
        {
            let q = if b[i] == b'[' { b']' } else { b[i] };
            i += 1;
            while i < b.len() {
                let v = b[i];
                i += 1;
                if v == q {
                    if b.get(i) == Some(&q) {
                        i += 1;
                    } else {
                        break;
                    }
                } else if v == b'\\' && mysql && i < b.len() {
                    i += 1;
                }
            }
        } else if b[i] == b'$'
            && matches!(
                dialect,
                "postgres" | "generic" | "snowflake" | "duckdb" | "h2"
            )
        {
            let n = tail[1..]
                .iter()
                .take(64)
                .take_while(|v| v.is_ascii_alphanumeric() || **v == b'_')
                .count()
                + 1;
            if tail.get(n) != Some(&b'$') {
                i += 1;
                continue;
            }
            let marker = &sql[i..=i + n];
            i += marker.len();
            i += sql[i..]
                .find(marker)
                .map_or(b.len() - i, |j| j + marker.len());
        } else {
            i += 1;
            continue;
        }
        mask[start..i].fill(b' ');
    }
    emit(from, b.len(), &mask, &mut out);
    out
}

pub fn sql(text: &str, dialect: Option<&str>) -> Result<Value> {
    if text.len() > 65536 {
        return Err(SgError::fail("limit", "SQL exceeds 64 KiB"));
    }
    let name = match dialect.unwrap_or("generic") {
        "postgresql" => "postgres",
        "tsql" | "mssql" => "sqlserver",
        "googlesql" => "bigquery",
        n => n,
    };
    let parser: &dyn Dialect = match name {
        "postgres" => &PostgreSqlDialect {},
        "sqlite" => &SQLiteDialect {},
        "mysql" | "mariadb" => &MySqlDialect {},
        "sqlserver" => &MsSqlDialect {},
        "duckdb" => &DuckDbDialect {},
        "snowflake" => &SnowflakeDialect {},
        "bigquery" => &BigQueryDialect {},
        "oracle" | "h2" | "generic" => &GenericDialect {},
        _ => return Err(SgError::fail("dialect", "Unknown SQL dialect")),
    };
    let statements = adapters::analyze_sql(text, dialect.map(|_| name));
    let mut issues = vec![];
    let mut parsed = 0;
    for (i, (raw, _)) in split(text, name).into_iter().take(64).enumerate() {
        let result = Parser::new(parser)
            .with_recursion_limit(32)
            .try_with_sql(&raw)
            .and_then(|mut p| p.parse_statements());
        match result {
            Ok(list) if !list.is_empty() => parsed += 1,
            _ => {
                if issues.len() < 4 {
                    issues.push(i + 1);
                }
            }
        }
    }
    let risky: Vec<_> = statements
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            s.risk
                .as_ref()
                .map(|risk| json!({"statement":i+1,"risk":risk}))
        })
        .take(8)
        .collect();
    let exact = !matches!(name, "oracle" | "h2" | "mariadb" | "generic");
    Ok(
        json!({"dialect":name,"grammar":if exact{"dialect"}else{"approximate"},"count":statements.len(),"parsed":parsed,"unparsed":issues,
        "omitted":statements.len().saturating_sub(64),"risks":risky,"native_status":"UNVERIFIED",
        "statements":statements.iter().take(8).map(|s|json!({"kind":s.kind,"dialect":s.dialect})).collect::<Vec<_>>() }),
    )
}

pub fn html(text: &str) -> Result<Value> {
    if text.len() > 512 * 1024 {
        return Err(SgError::fail("limit", "HTML exceeds 512 KiB"));
    }
    let doc = Html::parse_document(text);
    let mut ids = BTreeSet::new();
    let mut labels = BTreeSet::new();
    let mut issues = vec![];
    let mut elements = 0;
    let all = Selector::parse("*")
        .map_err(|_| SgError::internal("html", "Cannot parse universal selector"))?;
    for el in doc.select(&all) {
        elements += 1;
        if let Some(id) = el.attr("id") {
            if id.is_empty() || !ids.insert(id) {
                issues.push("empty_or_duplicate_id");
            }
        }
        if el.value().name() == "label" {
            if let Some(id) = el.attr("for") {
                labels.insert(id);
            }
        }
    }
    for el in doc.select(&all) {
        match el.value().name() {
            "input" | "select" | "textarea"
                if !matches!(
                    el.attr("type"),
                    Some("hidden" | "submit" | "reset" | "button")
                ) =>
            {
                if !el.attr("id").is_some_and(|id| labels.contains(id))
                    && !el.attr("aria-label").is_some_and(|s| !s.trim().is_empty())
                    && el.attr("aria-labelledby").is_none()
                    && !el
                        .ancestors()
                        .filter_map(scraper::ElementRef::wrap)
                        .any(|e| e.value().name() == "label")
                {
                    issues.push("unlabelled_control");
                }
            }
            "img" if el.attr("alt").is_none() => issues.push("missing_alt"),
            "a" if el
                .attr("href")
                .and_then(|s| s.strip_prefix('#'))
                .is_some_and(|id| !id.is_empty() && !ids.contains(id)) =>
            {
                issues.push("missing_fragment")
            }
            "label" if el.attr("for").is_some_and(|id| !ids.contains(id)) => {
                issues.push("missing_label_target")
            }
            _ => {}
        }
        for key in ["aria-labelledby", "aria-describedby", "aria-controls"] {
            if el
                .attr(key)
                .is_some_and(|ids_attr| ids_attr.split_whitespace().any(|id| !ids.contains(id)))
            {
                issues.push("missing_aria_reference");
            }
        }
    }
    let count = issues.len();
    issues.sort();
    issues.dedup();
    Ok(
        json!({"elements":elements,"ids":ids.len(),"issue_count":count,"issues":issues,"browser_status":"UNVERIFIED"}),
    )
}

pub fn regex(pattern: &str, sample: &str, replacement: Option<&str>) -> Result<Value> {
    if pattern.len() > 2048 || sample.len() > 8192 || replacement.is_some_and(|v| v.len() > 256) {
        return Err(SgError::fail(
            "limit",
            "Pattern, input or replacement exceeds the regex budget",
        ));
    }
    let re=regex::RegexBuilder::new(pattern).size_limit(256*1024).dfa_size_limit(512*1024).nest_limit(48).build()
        .map_err(|_|SgError::fail("regex","Invalid or oversized Rust regex. Lookaround and backreferences require another engine."))?;
    let mut spans = vec![];
    for caps in re.captures_iter(sample).take(9) {
        let row = caps
            .iter()
            .take(12)
            .map(|m| m.map(|v| [v.start(), v.end()]))
            .collect::<Vec<_>>();
        spans.push(row);
    }
    let more = spans.len() > 8;
    spans.truncate(8);
    let mut result = json!({"engine":"rust","unit":"UTF-8 bytes","matches":spans,"more":more,"omitted_groups":re.captures_len().saturating_sub(12)});
    if let Some(rep) = replacement {
        if more
            || sample
                .len()
                .saturating_mul(1 + rep.matches('$').count() * 8)
                > 65536
        {
            return Err(SgError::fail("limit", "Use a smaller replacement sample"));
        }
        let (preview, clipped) =
            util::truncate_budget(&util::redact(&re.replace_all(sample, rep)), 256);
        result["replacement"] = json!(preview);
        result["clipped"] = json!(clipped);
    }
    Ok(result)
}
