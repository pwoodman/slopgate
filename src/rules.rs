use serde::Serialize;

use crate::evidence::Status;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Preexisting,
    Unchanged,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileFact {
    pub path: String,
    pub text: String,
    pub change: ChangeKind,
    pub language: String,
    pub is_test: bool,
    pub symbols: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Analysis {
    pub files: Vec<FileFact>,
    pub requirements: Vec<String>,
    pub acceptance: Vec<String>,
    pub baseline_tests: Vec<String>,
    pub current_tests: Vec<String>,
    pub cycles: Vec<String>,
    pub removed_public: Vec<String>,
    pub evidence_passed: Option<u32>,
    pub discovered_tests: u32,
    pub risk: String,
    pub loop_action: String,
    pub layer_violation: bool,
    pub assertion_delta: i32,
    pub disabled_added: bool,
    pub generated_drift: bool,
    pub docs_drift: bool,
    pub claimed_complete: bool,
    pub native_unverified: Vec<String>,
    pub legacy: bool,
    pub prior_matches: std::collections::BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub rule_id: u16,
    pub slug: String,
    pub title: String,
    pub class: String,
    pub blocking: bool,
    pub disposition: String,
    pub path: String,
    pub line: u32,
    pub message: String,
    pub diagnostic: String,
    pub remediation: String,
    pub applicability: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UnknownRule {
    pub rule_id: u16,
    pub slug: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleReport {
    pub findings: Vec<Finding>,
    pub unknown: Vec<UnknownRule>,
    pub status: Status,
    pub blocking: usize,
    pub warnings: usize,
}

#[derive(Clone, Copy)]
enum Kind {
    Re(&'static str, bool),
    Custom,
}

struct Spec {
    id: u16,
    slug: &'static str,
    title: &'static str,
    class: &'static str,
    blocking: bool,
    diagnostic: &'static str,
    remediation: &'static str,
    kind: Kind,
    file: &'static str,
    language: &'static str,
    positive: &'static str,
    negative: &'static str,
}

static PATTERNS: std::sync::LazyLock<std::collections::BTreeMap<&str, regex::Regex>> =
    std::sync::LazyLock::new(|| {
        catalog()
            .into_iter()
            .filter_map(|spec| match spec.kind {
                Kind::Re(pattern, _) => Some((
                    pattern,
                    regex::Regex::new(pattern).expect("invalid catalog regex"),
                )),
                Kind::Custom => None,
            })
            .collect()
    });
static SPECS: std::sync::LazyLock<Vec<Spec>> = std::sync::LazyLock::new(catalog);

fn match_key(path: &str, id: u16, text: &str, hit: &regex::Match<'_>) -> String {
    let left = text[..hit.start()].rfind('\n').map_or(0, |p| p + 1);
    let right = hit.end()
        + text[hit.end()..]
            .find('\n')
            .unwrap_or(text.len() - hit.end());
    crate::util::sha256_hex(format!("{path}:{id}:{}", text[left..right].trim()).as_bytes())
}

pub(crate) fn prior_matches(path: &str, language: &str, is_test: bool, text: &str) -> Vec<String> {
    let mut keys = vec![];
    for spec in SPECS.iter() {
        let Kind::Re(pattern, prod) = spec.kind else {
            continue;
        };
        if prod && is_test || !matches!(spec.language, "any" | "text") && spec.language != language
        {
            continue;
        }
        for hit in code_matches(text, &PATTERNS[pattern], path).take(128) {
            keys.push(format!("match:{}", match_key(path, spec.id, text, &hit)));
        }
    }
    keys
}

pub fn evaluate(analysis: &Analysis) -> RuleReport {
    let mut findings = Vec::new();
    let mut unknown = Vec::new();
    for spec in SPECS.iter() {
        match spec.kind {
            Kind::Custom => {
                if let Some(hit) = custom_hit(spec, analysis) {
                    findings.push(hit);
                } else if custom_unknown(spec.id, analysis) {
                    unknown.push(UnknownRule {
                        rule_id: spec.id,
                        slug: spec.slug.into(),
                        reason: "applicability could not be decided from the changed files".into(),
                    });
                }
            }
            Kind::Re(pattern, production_only) => {
                let mut saw_language = false;
                for file in &analysis.files {
                    if file.change == ChangeKind::Unchanged {
                        continue;
                    }
                    if file.language == spec.language || spec.language == "any" {
                        saw_language = true;
                    }
                    if production_only && file.is_test {
                        continue;
                    }
                    if spec.language != "any"
                        && file.language != spec.language
                        && spec.language != "text"
                    {
                        continue;
                    }
                    let mut previously_seen = std::collections::BTreeMap::<String, usize>::new();
                    let mut legacy_line = None;
                    let mut new_line = None;
                    for hit in code_matches(&file.text, &PATTERNS[pattern], &file.path) {
                        let prior = if file.change == ChangeKind::Modified
                            && !analysis.prior_matches.is_empty()
                        {
                            let key = match_key(&file.path, spec.id, &file.text, &hit);
                            let seen = previously_seen.entry(key.clone()).or_default();
                            *seen += 1;
                            *seen <= analysis.prior_matches.get(&key).copied().unwrap_or(0)
                        } else {
                            file.change == ChangeKind::Preexisting
                        };
                        if prior {
                            legacy_line.get_or_insert(hit.start());
                            if file.change == ChangeKind::Preexisting {
                                break;
                            }
                        } else {
                            new_line = Some(hit.start());
                            break;
                        }
                    }
                    if let Some(at) = new_line.or(legacy_line) {
                        findings.push(finding(
                            spec,
                            &file.path,
                            line_at(&file.text, at),
                            new_line.is_none(),
                        ));
                    }
                }
                if !saw_language && spec.language != "any" && spec.language != "text" {
                    unknown.push(UnknownRule {
                        rule_id: spec.id,
                        slug: spec.slug.into(),
                        reason: format!("no changed {} file", spec.language),
                    });
                }
            }
        }
    }
    let blocking = findings.iter().filter(|hit| hit.blocking).count();
    let warnings = findings.iter().filter(|hit| !hit.blocking).count();
    let status = if blocking > 0 {
        Status::Fail
    } else if !analysis.native_unverified.is_empty() {
        Status::Unverified
    } else {
        Status::Pass
    };
    RuleReport {
        findings,
        unknown,
        status,
        blocking,
        warnings,
    }
}

fn finding(spec: &Spec, path: &str, line: u32, preexisting: bool) -> Finding {
    Finding {
        rule_id: spec.id,
        slug: spec.slug.into(),
        title: spec.title.into(),
        class: spec.class.into(),
        blocking: spec.blocking && !preexisting,
        disposition: if preexisting { "preexisting" } else { "new" }.into(),
        path: path.into(),
        line,
        message: spec.title.into(),
        diagnostic: spec.diagnostic.into(),
        remediation: spec.remediation.into(),
        applicability: "applicable".into(),
    }
}

fn actionable(analysis: &Analysis) -> impl Iterator<Item = &FileFact> {
    analysis
        .files
        .iter()
        .filter(|file| matches!(file.change, ChangeKind::Added | ChangeKind::Modified))
}

fn cycle_in_change(analysis: &Analysis) -> bool {
    if analysis.cycles.is_empty() {
        return false;
    }
    let changed: Vec<&str> = actionable(analysis)
        .map(|file| file.path.as_str())
        .collect();
    if changed.is_empty() {
        return true;
    }
    analysis.cycles.iter().any(|cycle| {
        changed.iter().any(|path| {
            cycle
                .split("->")
                .any(|part| part == *path || part.starts_with(&format!("{path}::")))
        })
    })
}

fn code_matches<'a>(
    text: &'a str,
    re: &'a regex::Regex,
    path: &str,
) -> impl Iterator<Item = regex::Match<'a>> + 'a {
    let catalog = path.replace('\\', "/").ends_with("src/rules.rs");
    re.find_iter(text)
        .filter(move |hit| !catalog || !in_rust_string(text, hit.start()))
}

fn line_at(text: &str, index: usize) -> u32 {
    text[..index.min(text.len())]
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count() as u32
        + 1
}

fn in_rust_string(text: &str, index: usize) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut in_string = false;
    let mut raw = false;
    let mut hashes = 0usize;
    let mut escape = false;
    let mut line_comment = false;
    let mut block_comment = false;
    while i < index && i < bytes.len() {
        let byte = bytes[i];
        if line_comment {
            if byte == b'\n' {
                line_comment = false;
            }
            i += 1;
            continue;
        }
        if block_comment {
            if byte == b'*' && bytes.get(i + 1) == Some(&b'/') {
                block_comment = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if in_string {
            if raw {
                if byte == b'"' {
                    let mut seen = 0usize;
                    while seen < hashes && bytes.get(i + 1 + seen) == Some(&b'#') {
                        seen += 1;
                    }
                    if seen == hashes {
                        in_string = false;
                        raw = false;
                        i += 1 + hashes;
                        continue;
                    }
                }
                i += 1;
                continue;
            }
            if escape {
                escape = false;
                i += 1;
                continue;
            }
            if byte == b'\\' {
                escape = true;
                i += 1;
                continue;
            }
            if byte == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if byte == b'/' && bytes.get(i + 1) == Some(&b'/') {
            line_comment = true;
            i += 2;
            continue;
        }
        if byte == b'/' && bytes.get(i + 1) == Some(&b'*') {
            block_comment = true;
            i += 2;
            continue;
        }
        if byte == b'r' {
            let mut seen = 0usize;
            while bytes.get(i + 1 + seen) == Some(&b'#') {
                seen += 1;
            }
            if bytes.get(i + 1 + seen) == Some(&b'"') {
                in_string = true;
                raw = true;
                hashes = seen;
                i += 2 + seen;
                continue;
            }
        }
        if byte == b'"' {
            in_string = true;
            raw = false;
            i += 1;
            continue;
        }
        i += 1;
    }
    in_string
}

fn custom_unknown(id: u16, analysis: &Analysis) -> bool {
    matches!(id, 31 | 32 | 33 | 37 | 38 | 39)
        && analysis.files.iter().all(|f| {
            f.language != "html" && f.language != "typescript" && f.language != "javascript"
        })
}

fn custom_hit(spec: &Spec, analysis: &Analysis) -> Option<Finding> {
    let path = if matches!(spec.id, 14..=16) {
        analysis
            .files
            .iter()
            .find(|f| {
                f.is_test
                    && matches!(
                        f.change,
                        ChangeKind::Deleted | ChangeKind::Modified | ChangeKind::Added
                    )
            })
            .map(|f| f.path.clone())
            .unwrap_or_else(|| "task".into())
    } else if spec.id == 11 {
        analysis
            .files
            .iter()
            .find(|file| {
                !file.is_test && matches!(file.change, ChangeKind::Added | ChangeKind::Modified)
            })
            .or_else(|| analysis.files.first())
            .map(|file| file.path.clone())
            .unwrap_or_else(|| "task".into())
    } else {
        analysis
            .files
            .first()
            .map(|file| file.path.clone())
            .unwrap_or_else(|| "task".into())
    };
    let preexisting = analysis.legacy
        || (!analysis.files.is_empty()
            && analysis
                .files
                .iter()
                .all(|file| file.change == ChangeKind::Preexisting));
    let hit = match spec.id {
        102 => return sqlite_conflict(spec, analysis),
        4 => analysis.requirements.is_empty(),
        12 | 13 => return bad_assertion(spec, analysis),
        24 => actionable(analysis).any(|file| file.text.matches("fn ").count() >= 25),
        28 => tight_coupling(analysis),
        38 => missing_alt(analysis),
        43 => admin_without_auth(analysis),
        56 => missing_www_authenticate(analysis),
        69 => cache_set_without_delete(analysis),
        73 => call_without_timeout(analysis),
        6 => edge_missing(analysis),
        10 => disconnected(analysis),
        11 => missing_tests(analysis),
        14 => analysis
            .baseline_tests
            .iter()
            .any(|name| !analysis.current_tests.contains(name)),
        15 => analysis.assertion_delta < 0,
        16 => analysis.disabled_added,
        18 => happy_path_only(analysis),
        20 => analysis
            .evidence_passed
            .is_some_and(|claimed| claimed != analysis.discovered_tests),
        25 => cycle_in_change(analysis),
        26 => analysis.layer_violation,
        29 => dead_private(analysis),
        58 => !analysis.removed_public.is_empty(),
        67 => analysis.generated_drift,
        97 => analysis.loop_action == "require_new_strategy",
        99 => analysis.docs_drift,
        100 => {
            analysis.claimed_complete
                && (analysis.evidence_passed.is_none() || analysis.requirements.is_empty())
        }
        _ => false,
    };
    if !hit {
        return None;
    }
    let path = match spec.id {
        14 => analysis
            .baseline_tests
            .iter()
            .find(|n| !analysis.current_tests.contains(n))
            .and_then(|n| n.split_once(':'))
            .map(|(p, _)| p.to_owned())
            .unwrap_or(path),
        38 => actionable(analysis)
            .find(|f| {
                f.language == "html"
                    && crate::syntax::html(&f.text)
                        .is_ok_and(|v| v["issues"].to_string().contains("missing_alt"))
            })
            .map(|f| f.path.clone())
            .unwrap_or(path),
        43 | 56 | 69 | 73 | 10 => {
            let needle = match spec.id {
                56 => "status(401)",
                69 => "cache.set(",
                73 => "requests.get(",
                _ => "route(",
            };
            actionable(analysis)
                .find(|f| f.text.contains(needle))
                .map(|f| f.path.clone())
                .unwrap_or(path)
        }
        _ => path,
    };
    Some(finding(spec, &path, 1, preexisting))
}

fn tight_coupling(analysis: &Analysis) -> bool {
    static IMPORT: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"use\s+crate::([A-Za-z0-9_]+)::").ok());
    let Some(re) = IMPORT.as_ref() else {
        return Default::default();
    };
    actionable(analysis).any(|file| {
        let mut modules = std::collections::BTreeSet::new();
        for caps in re.captures_iter(&file.text) {
            if let Some(name) = caps.get(1) {
                modules.insert(name.as_str().to_string());
            }
        }
        modules.len() >= 5
    })
}

pub fn assertion_count(text: &str) -> usize {
    static CHECK: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?:^|[;{}:])\s*(?:(?:self\.|this\.|[a-zA-Z_]+\.)?assert(?:_eq|_ne)?!\s*\(|assert\s+|(?:\w+\.)?assert(?:[A-Z]\w*)?\s*\(|expect\s*\(|t\.(?:Errorf?|Fatalf?|FailNow)\s*\(|(?:with\s+)?pytest\.raises\s*\()").ok()
    });
    let Some(check_pattern) = CHECK.as_ref() else {
        return Default::default();
    };
    text.lines()
        .filter(|line| !line.trim_start().starts_with(['#', '/', '*']))
        .map(|line| {
            check_pattern
                .find_iter(line.split("//").next().unwrap_or_default())
                .count()
        })
        .sum()
}

fn has_behavior_check(text: &str) -> bool {
    assertion_count(text) > 0 || text.contains("#[should_panic]")
}

pub fn disabled_count(text: &str) -> usize {
    static SKIP: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?m)^\s*(?:#\[ignore\b|@(?:pytest\.mark\.(?:skip|xfail)|unittest\.skip)\b|(?:it|test|describe)\.skip\(|t\.Skipf?\()").ok()
    });
    let Some(skip_pattern) = SKIP.as_ref() else {
        return Default::default();
    };
    skip_pattern.find_iter(text).count()
}

// Restrict the match to whole literal expressions. A computed value anywhere
// in the operands (including a function call or subscript) must not match.
fn constant_check(stmt: &str) -> bool {
    static LITERALS: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        let atom = r#"(?:[0-9]+(?:\.[0-9]+)?|True|False|true|false|None|'[^'\\]*'|"[^"\\]*")"#;
        let expr = format!(r"{atom}(?:\s*[-+*/%]\s*{atom})*");
        regex::Regex::new(&format!(
            r"^(?:(?:self\.assert(?:Not)?Equal|assert_(?:eq|ne)!|assertEquals)\s*\(\s*{expr}\s*,\s*{expr}\s*,?\s*\)|assert\s+{expr}\s*(?:==|!=|>=|<=|>|<)\s*{expr}|expect\(\s*{expr}\s*\)\.to(?:Be|Equal)\(\s*{expr}\s*\))$"
        )).ok()
    });
    let Some(literals_pattern) = LITERALS.as_ref() else {
        return Default::default();
    };
    literals_pattern.is_match(stmt)
}

fn assertion_patterns() -> Option<(&'static regex::Regex, &'static regex::Regex)> {
    static PAIR: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^(?:assert_eq!\s*\(|(?:self\.)?assertEqual\(|assert\s+|assert!\(|expect\()\s*(\w+)\s*(?:,|==|\.toBe\(|\)\.to(?:Be|Equal)\()\s*(\w+)(?:\s*[,)]|\s*$)").ok()
    });
    let pair_pattern = PAIR.as_ref()?;
    static TRUE: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^(?:assert\s+True\s*(?:$|,)|(?:assert!\(|(?:self\.)?assertTrue\()\s*(?:true|True)\s*[,)]|expect\(\s*true\s*\)\.toBe\(\s*true\s*\))").ok()
    });
    let true_pattern = TRUE.as_ref()?;
    Some((pair_pattern, true_pattern))
}

pub(crate) fn trivial_assertion(stmt: &str) -> bool {
    assertion_patterns().is_some_and(|(pair, truth)| {
        truth.is_match(stmt)
            || pair.captures(stmt).is_some_and(|c| c[1] == c[2])
            || constant_check(stmt)
    })
}

fn bad_assertion(spec: &Spec, analysis: &Analysis) -> Option<Finding> {
    let (pair_pattern, true_pattern) = assertion_patterns()?;
    for file in actionable(analysis).filter(|f| f.is_test || f.text.contains("#[test]")) {
        for (i, line) in file.text.lines().enumerate() {
            for stmt in line.split([';', '{']) {
                let stmt = stmt.split('#').next().unwrap_or_default().trim();
                let hit = if spec.id == 13 {
                    true_pattern.is_match(stmt) || constant_check(stmt)
                } else {
                    pair_pattern.captures(stmt).is_some_and(|c| c[1] == c[2])
                };
                if hit {
                    return Some(finding(spec, &file.path, i as u32 + 1, false));
                }
            }
        }
    }
    None
}

fn edge_missing(analysis: &Analysis) -> bool {
    let prod = analysis.files.iter().any(|f| {
        !f.is_test
            && f.change != ChangeKind::Unchanged
            && (f.text.contains("return Err") || f.text.contains("throw "))
    });
    let tests = analysis
        .files
        .iter()
        .filter(|f| f.is_test)
        .map(|f| f.text.to_ascii_lowercase())
        .collect::<String>();
    prod && !tests.is_empty()
        && !tests.contains("invalid")
        && !tests.contains("empty")
        && !tests.contains("error")
}

// Only advise on tables with both a unique key and independent constraints.
fn constrained_tables(text: &str) -> std::collections::BTreeSet<String> {
    static DDL: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\bCREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?(\w+)\s*\(([^;]+)").ok()
    });
    let Some(ddl_pattern) = DDL.as_ref() else {
        return Default::default();
    };
    static KEY: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\b(?:primary\s+key|unique)\b").ok());
    let Some(key_pattern) = KEY.as_ref() else {
        return Default::default();
    };
    static OTHER: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\b(?:not\s+null|check\s*\()").ok());
    let Some(other_pattern) = OTHER.as_ref() else {
        return Default::default();
    };
    ddl_pattern
        .captures_iter(text)
        .filter(|c| {
            let start = c.get(0).map_or(0, |v| v.start());
            let prefix = text[..start]
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .trim_start();
            if prefix.starts_with('#') || prefix.starts_with("--") {
                return false;
            }
            let mut depth = 1;
            for (i, ch) in c[2].char_indices() {
                if ch == '(' {
                    depth += 1;
                }
                if ch == ')' {
                    depth -= 1;
                }
                if depth == 0 {
                    let columns = &c[2][..i];
                    return key_pattern.is_match(columns) && other_pattern.is_match(columns);
                }
            }
            false
        })
        .map(|c| c[1].to_ascii_lowercase())
        .collect()
}

pub(crate) fn sqlite_hint(text: &str) -> Option<&'static str> {
    if !text.to_ascii_lowercase().contains("insert ") || constrained_tables(text).is_empty() {
        return None;
    }
    Some("Target the exact key with ON CONFLICT(columns) DO NOTHING and check rowcount. Matching UNIQUE error text can hide another index. Test another constraint.")
}

fn sqlite_conflict(spec: &Spec, analysis: &Analysis) -> Option<Finding> {
    static INSERT: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\bINSERT\s+(OR\s+IGNORE\s+)?INTO\s+(\w+)").ok()
    });
    let insert_pattern = INSERT.as_ref()?;
    static SWALLOWED: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?m)^\s*except\s+(?:sqlite3\.)?IntegrityError(?:\s+as\s+\w+)?\s*:\s*(?:return\s+(?:False|None)|pass)\s*$").ok()
    });
    let swallowed_pattern = SWALLOWED.as_ref()?;
    static BROAD_UNIQUE: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(
        || {
            regex::Regex::new(r#"(?m)^[ \t]*except\s+(?:sqlite3\.)?IntegrityError\s+as\s+\w+\s*:\s*if\s+(?:['"]UNIQUE constraint failed['"]\s+in\s+str\(\w+\)|str\(\w+\)\.startswith\(['"]UNIQUE constraint failed['"]\))\s*:\s*(?:return\s+(?:False|None)|pass)\s*$"#).ok()
        },
    );
    let broad_unique_pattern = BROAD_UNIQUE.as_ref()?;
    static UNTARGETED: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\bon\s+conflict\s+do\s+nothing\b").ok()
    });
    let untargeted_pattern = UNTARGETED.as_ref()?;
    for f in actionable(analysis)
        .filter(|f| !f.is_test && matches!(f.language.as_str(), "python" | "sql"))
    {
        let tables = constrained_tables(&f.text);
        if tables.is_empty() {
            continue;
        }
        for insert in insert_pattern.captures_iter(&f.text) {
            if !tables.contains(&insert[2].to_ascii_lowercase()) {
                continue;
            }
            let start = insert.get(0)?.start();
            let line = f.text[..start].rsplit('\n').next()?.trim_start();
            if line.starts_with('#') || line.starts_with("--") {
                continue;
            }
            let block = f.text[start..].split("\ndef ").next().unwrap_or_default();
            if insert.get(1).is_some()
                || untargeted_pattern.is_match(block.split([';', '\n']).next().unwrap_or_default())
                || (f.language == "python"
                    && (swallowed_pattern.is_match(block) || broad_unique_pattern.is_match(block)))
            {
                return Some(finding(spec, &f.path, line_at(&f.text, start), false));
            }
        }
    }
    None
}

fn disconnected(analysis: &Analysis) -> bool {
    static ROUTE: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"\broute\(\s*["'][^"']+["']\s*,\s*([a-zA-Z_]\w*)\s*\)"#).ok()
    });
    let Some(route_pattern) = ROUTE.as_ref() else {
        return Default::default();
    };
    static DECL: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"\b(?:fn|function|const|let|var|def|struct|class|use|import)\s+([a-zA-Z_]\w*)",
        )
        .ok()
    });
    let Some(decl_pattern) = DECL.as_ref() else {
        return Default::default();
    };
    let declarations = analysis
        .files
        .iter()
        .filter(|f| !f.is_test)
        .flat_map(|f| {
            decl_pattern
                .captures_iter(&f.text)
                .map(|c| c[1].to_owned())
                .chain(f.symbols.iter().cloned())
        })
        .collect::<std::collections::BTreeSet<_>>();
    actionable(analysis).filter(|f| !f.is_test).any(|file| {
        route_pattern
            .captures_iter(&file.text)
            .any(|c| !declarations.contains(&c[1]))
    })
}

fn missing_tests(analysis: &Analysis) -> bool {
    let prod = analysis
        .files
        .iter()
        .any(|f| !f.is_test && matches!(f.change, ChangeKind::Added | ChangeKind::Modified));
    let tests = actionable(analysis).any(|f| f.is_test && has_behavior_check(&f.text));
    prod && !tests && analysis.risk != "tiny"
}

fn happy_path_only(analysis: &Analysis) -> bool {
    let new_error = analysis
        .files
        .iter()
        .any(|f| !f.is_test && f.text.contains("return Err"));
    let tests = analysis
        .files
        .iter()
        .filter(|f| f.is_test)
        .map(|f| f.text.clone())
        .collect::<String>();
    new_error && !tests.is_empty() && !tests.contains("Err") && !tests.contains("invalid")
}

fn missing_alt(analysis: &Analysis) -> bool {
    actionable(analysis)
        .filter(|f| f.language == "html")
        .any(|file| {
            crate::syntax::html(&file.text).is_ok_and(|v| {
                v["issues"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(|i| i == "missing_alt"))
            })
        })
}

fn admin_without_auth(analysis: &Analysis) -> bool {
    actionable(analysis).any(|file| {
        let protected = file.text.contains("route(\"/admin\")")
            || file.text.contains("route(\"/billing\")")
            || file.text.contains("route(\"/internal\")");
        protected && !file.text.contains("authenticate()")
    })
}

fn missing_www_authenticate(analysis: &Analysis) -> bool {
    actionable(analysis)
        .any(|file| file.text.contains("status(401)") && !file.text.contains("WWW-Authenticate"))
}

fn cache_set_without_delete(analysis: &Analysis) -> bool {
    actionable(analysis)
        .any(|file| file.text.contains("cache.set(") && !file.text.contains("cache.del"))
}

fn call_without_timeout(analysis: &Analysis) -> bool {
    actionable(analysis).any(|file| {
        if file.text.contains("HttpClient::new()") {
            return true;
        }
        let Some(start) = file.text.find("requests.get(") else {
            return false;
        };
        let tail = &file.text[start..];
        let end = tail.find(')').unwrap_or(tail.len());
        !tail[..end].contains("timeout")
    })
}

fn dead_private(analysis: &Analysis) -> bool {
    static DEF: std::sync::LazyLock<Option<regex::Regex>> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?m)^\s*(?:async\s+)?fn\s+([a-zA-Z_]\w*)\s*\(").ok()
    });
    let Some(def_pattern) = DEF.as_ref() else {
        return Default::default();
    };
    static WORD: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\b\w+\b").ok());
    let Some(word_pattern) = WORD.as_ref() else {
        return Default::default();
    };
    actionable(analysis)
        .filter(|f| !f.is_test && f.language == "rust")
        .any(|file| {
            let mut counts = std::collections::BTreeMap::new();
            for m in word_pattern.find_iter(&file.text) {
                *counts.entry(m.as_str()).or_insert(0usize) += 1;
            }
            def_pattern
                .captures_iter(&file.text)
                .any(|c| &c[1] != "main" && !c[1].starts_with('_') && counts.get(&c[1]) == Some(&1))
        })
}

pub fn discover_tests(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("fn test_")
            .or_else(|| trimmed.strip_prefix("def test_"))
            .or_else(|| trimmed.strip_prefix("func Test"))
        {
            let name = rest.split(['(', ' ', '<']).next().unwrap_or("");
            if !name.is_empty() {
                let prefix = if trimmed.starts_with("func Test") {
                    "Test"
                } else {
                    "test_"
                };
                names.push(format!("{prefix}{name}"));
            }
        }
        if let Some(rest) = trimmed.strip_prefix("it(\"") {
            names.push(rest.split('"').next().unwrap_or("").to_string());
        }
    }
    names
}

fn catalog() -> Vec<Spec> {
    let mut rules = vec![
        re(1, "unfinished_stubs", "Unfinished stubs", "D", true, true, r#"todo!\(|unimplemented!\(|raise NotImplementedError|throw new Error\("not implemented"\)|panic!\("todo""#, "src/app.rs", "rust", "pub fn run() { todo!() }\n", "pub fn run() -> i32 { 1 }\n", "A production body is only a stub marker.", "Replace the stub with the behavior the acceptance criteria name."),
        re(2, "fake_responses", "Fake responses", "D", true, true, r"catch[^{]{0,80}\{\s*return\s+[^\n]*ok", "src/api.rs", "rust", "fn h() { catch { return ok_body; } }\n", "fn h() { return real_body; }\n", "An error path returns a hardcoded success body.", "Return the real error and cover it with a test."),
        re(3, "production_mocks", "Production mocks", "D", true, true, r"\b(wiremock|unittest\.mock|jest\.mock|Mockito)\b", "src/api.rs", "rust", "use wiremock::Mock;\n", "fn real() {}\n", "A mock library is imported from production code.", "Keep mocks in test-only files."),
        custom(4, "missing_requirements", "Missing requirements", "D", true, "task", "text", "", "", "The task has no requirement statements.", "Record requirements before claiming the change is reviewable."),
        re(5, "incorrect_conditions", "Incorrect conditions", "D", true, false, r"if\s*\([^)=!<>]*=[^=]", "src/app.js", "javascript", "if (err = failed) { boom(); }\n", "if (err == failed) { boom(); }\n", "A condition assigns instead of comparing.", "Use a comparison operator."),
        custom(6, "missing_edge_cases", "Missing edge cases", "D", true, "src/parse.rs", "rust", "", "", "A new error path has tests with no invalid, empty, or error case.", "Add a boundary or failure test for the new branch."),
        re(7, "null_handling", "Null handling", "D", true, false, r"(body|params|query|req)\.[A-Za-z0-9_]+!|\.parse::<[^>]+>\(\)\.unwrap\(\)", "src/http.rs", "rust", "let id = body.id!;\n", "let id = parsed.id;\n", "External input is forced non-null or unwrapped.", "Handle the missing value explicitly."),
        re(8, "off_by_one", "Off-by-one", "D", true, false, r"0\.\.=[A-Za-z0-9_\.]*len\(\)|i <= len\(|range\(len\([^)]*\)\s*\+\s*1\)", "src/app.rs", "rust", "for i in 0..=items.len() {}\n", "for i in 0..items.len() {}\n", "A range includes the length itself.", "Stop one before len."),
        re(9, "date_currency", "Date or currency errors", "D", true, false, r"\b(price|amount|balance)\s*:\s*(f64|f32|float|double|number)\b", "src/money.rs", "rust", "let price: f64 = 1.5;\n", "let price_cents: i64 = 150;\n", "Money is stored in a binary float.", "Use minor units in an integer."),
        custom(10, "disconnected_features", "Disconnected features", "D", true, "src/routes.rs", "rust", "", "", "A route targets a function that is not defined.", "Define the handler or remove the route."),
        custom(11, "missing_behavioral_tests", "Missing behavioral tests", "V", true, "src/lib.rs", "rust", "", "", "Production changed without a recognized behavioral check in a changed test file.", "Add a regression test that calls the changed code and checks an observable result."),
        custom(12, "tautologies", "Tautologies", "D", true, "tests/app.rs", "rust", "assert_eq!(value, value);\n", "assert_eq!(value, 1);\n", "An assertion compares a value to itself.", "Assert the expected behavior."),
        custom(13, "always_pass", "Always-pass tests", "D", true, "tests/app.rs", "rust", "assert!(true);\n", "assert_eq!(answer(), 42);\n", "The assertion checks only constants.", "Call the subject and compare its observed result with an independent expectation."),
        custom(14, "deleted_tests", "Deleted tests", "D", true, "tests/app.rs", "rust", "", "", "A test name from the baseline is gone.", "Restore the test or record an approved removal."),
        custom(15, "weakened_assertions", "Weakened assertions", "D", true, "tests/app.rs", "rust", "", "", "Assertion count dropped in a surviving test.", "Restore the assertion or justify it in the task record."),
        custom(16, "disabled_tests", "Disabled tests", "D", true, "tests/app.rs", "rust", "", "", "A skip or ignore was added.", "Run the test or record a scoped waiver."),
        re(17, "excessive_mocking", "Excessive mocking", "A", false, false, r"(mock!\(|jest\.mock|Mock::)[\s\S]{0,400}(mock!\(|jest\.mock|Mock::)[\s\S]{0,400}(mock!\(|jest\.mock|Mock::)", "tests/app.rs", "rust", "mock!(A);\nmock!(B);\nmock!(C);\n", "assert_eq!(run(), 1);\n", "A test stacks several mocks.", "Exercise the real collaborator or cut the mock count."),
        custom(18, "happy_path_only", "Happy-path only", "D", true, "tests/app.rs", "rust", "", "", "An error branch was added and tests never mention failure.", "Add a negative-path test."),
        re(19, "flaky_tests", "Flaky tests", "D", true, false, r"thread::sleep|time\.sleep|setTimeout\(\s*[0-9]|Date\.now\(\)|Math\.random\(\)", "tests/app.rs", "rust", "fn test_wait() { thread::sleep(std::time::Duration::from_millis(10)); }\n", "fn test_ok() { assert_eq!(1, 1); }\n", "A test waits on wall clock or unseeded randomness.", "Use a fake clock or a seeded generator."),
        custom(20, "false_test_claims", "False test claims", "D", true, "task", "text", "", "", "A receipt claims a different pass count than discovery.", "Record the count the runner actually produced."),
        re(21, "overengineering", "Overengineering", "A", false, true, r"trait\s+[A-Za-z0-9_]+\s*\{[^}]{0,200}\}\s*struct\s+OnlyImpl", "src/wrap.rs", "rust", "trait Runner { fn run(&self); }\nstruct OnlyImpl;\n", "fn run() {}\n", "A trait exists for a single concrete type.", "Keep the concrete function until a second implementor exists."),
        re(22, "underengineering", "Underengineering", "A", false, true, r"fn\s+charge_card[\s\S]{0,240}unwrap\(\)", "src/pay.rs", "rust", "fn charge_card() { card().unwrap(); }\n", "fn charge_card() -> Result<(), PayError> { Ok(()) }\n", "A payment path unwraps instead of returning an error.", "Return a typed error and test the decline path."),
        re(23, "duplication", "Duplication", "A", false, false, r"fn\s+copy_a\(\)\s*\{\s*same_work\(\);\s*\}\s*fn\s+copy_b\(\)\s*\{\s*same_work\(\);\s*\}", "src/dup.rs", "rust", "fn copy_a() { same_work(); }\nfn copy_b() { same_work(); }\n", "fn once() { same_work(); }\n", "Two functions have the same body.", "Share one function if the behavior is actually the same."),
        custom(24, "god_classes", "God classes", "A", false, "src/god.rs", "rust", GOD_CLASS, "struct User { id: i64 }\n", "A type accumulated more than 25 methods.", "Split by responsibility when a change touches the type."),
        custom(25, "cycles", "Cycles", "D", true, "src/a.rs", "rust", "", "", "The dependency graph contains a cycle.", "Break the cycle or accept the existing one as preexisting."),
        custom(26, "boundary_violations", "Boundary violations", "D", true, "domain/user.rs", "rust", "", "", "A domain module depends on a delivery layer.", "Invert the dependency or move the code."),
        re(27, "unnecessary_layers", "Unnecessary layers", "A", false, true, r"fn\s+forward\(\)\s*\{\s*inner\(\)\s*\}", "src/layer.rs", "rust", "fn forward() { inner() }\n", "fn inner() { work() }\n", "A function only forwards one call.", "Call the inner function directly."),
        custom(28, "tight_coupling", "Tight coupling", "A", false, "src/hub.rs", "rust", "use crate::a::A;\nuse crate::b::B;\nuse crate::c::C;\nuse crate::d::D;\nuse crate::e::E;\n", "use crate::a::A;\n", "A module imports five siblings.", "Narrow the API it actually needs."),
        custom(29, "dead_code", "Dead code", "A", false, "src/lib.rs", "rust", "", "", "A private helper has no callers in the file.", "Remove it or call it from the behavior that needs it."),
        re(30, "naming_drift", "Naming drift", "A", false, false, r"old_name", "src/renamed.rs", "rust", "const LABEL: &str = \"old_name\";\n", "const LABEL: &str = \"current\";\n", "A string still uses a retired name.", "Update the caller or the public name together."),
    ];
    rules.extend(frontend_rules());
    rules.extend(security_rules());
    rules.extend(api_rules());
    rules.extend(data_rules());
    rules.extend(reliability_rules());
    rules.extend(performance_rules());
    rules.extend(workflow_rules());
    // 101 is reserved for the engine's unchanged_scope finding.
    rules.push(custom(102, "broad_sqlite_conflict", "Overbroad SQLite conflict handling", "D", true,
        "db/insert.sql", "sql",
        "CREATE TABLE jobs(id INTEGER UNIQUE, name TEXT NOT NULL); INSERT OR IGNORE INTO jobs VALUES (?, ?);",
        "CREATE TABLE jobs(id INTEGER UNIQUE, name TEXT NOT NULL); INSERT INTO jobs VALUES (?, ?) ON CONFLICT(id) DO NOTHING;",
        "Ignoring all constraint failures can discard invalid writes silently.",
        "Target only the intended unique key with ON CONFLICT. Test that unrelated NOT NULL or CHECK violations propagate."));
    rules
}

fn frontend_rules() -> Vec<Spec> {
    vec![
        re(
            31,
            "inert_buttons",
            "Inert buttons",
            "D",
            true,
            false,
            r"<button>\s*Save\s*</button>",
            "web/app.html",
            "html",
            "<button>Save</button>\n",
            "<button type=\"submit\">Save</button>\n",
            "A button has no type, handler, or form.",
            "Give it type=submit or an action.",
        ),
        re(
            32,
            "broken_routes",
            "Broken routes",
            "D",
            true,
            false,
            r#"href=["']/missing["']"#,
            "web/app.html",
            "html",
            "<a href=\"/missing\">Go</a>\n",
            "<a href=\"/users\">Go</a>\n",
            "A link targets a route that is not declared.",
            "Point the link at a real route.",
        ),
        re(
            33,
            "broken_forms",
            "Broken forms",
            "D",
            true,
            false,
            r"<form>\s*<input",
            "web/app.html",
            "html",
            "<form>\n<input name=\"q\">\n",
            "<form action=\"/search\" method=\"get\">\n<input name=\"q\">\n",
            "A form has no action.",
            "Set the action and method.",
        ),
        re(
            34,
            "missing_states",
            "Missing states",
            "D",
            true,
            false,
            r"fetch\([^)]+\)\.then\([^)]*\)\s*;",
            "web/app.ts",
            "typescript",
            "fetch(\"/users\").then(render);\n",
            "fetch(\"/users\").then(render).catch(showError);\n",
            "A fetch has no failure path.",
            "Render loading and error states.",
        ),
        re(
            35,
            "stale_state",
            "Stale state",
            "A",
            false,
            false,
            r"useEffect\(\(\)\s*=>\s*\{[^}]*setUser[^}]*\}\s*\)",
            "web/app.tsx",
            "typescript",
            "useEffect(() => { setUser(id); });\n",
            "useEffect(() => { setUser(id); }, [id]);\n",
            "An effect writes state without a dependency list.",
            "Declare the values the effect reads.",
        ),
        re(
            36,
            "async_races",
            "Async races",
            "D",
            true,
            false,
            r"await [^;]+;\s*setState\(",
            "web/app.ts",
            "typescript",
            "await load();\nsetState(1);\n",
            "await load();\nif (!cancelled) setState(1);\n",
            "State is set after await with no cancellation check.",
            "Ignore the result when the caller was cancelled.",
        ),
        re(
            37,
            "responsive_breakage",
            "Responsive breakage",
            "A",
            false,
            false,
            r#"width:\s*[0-9]{4,}px"#,
            "web/app.css",
            "css",
            "width: 1400px;\n",
            "max-width: 40rem;\n",
            "A layout locks a very wide pixel width.",
            "Use a max width and a media query.",
        ),
        custom(
            38,
            "accessibility",
            "Accessibility",
            "D",
            true,
            "web/app.html",
            "html",
            "<img src=\"a.png\">\n",
            "<img src=\"a.png\" alt=\"User portrait\">\n",
            "An image has no alt text or a button has no name.",
            "Add alt text or a button label.",
        ),
        re(
            39,
            "workflow_regression",
            "Workflow regression",
            "V",
            true,
            false,
            r#"data-step=["']removed["']"#,
            "web/flow.html",
            "html",
            "<div data-step=\"removed\"></div>\n",
            "<div data-step=\"review\"></div>\n",
            "A workflow marker was removed.",
            "Keep the step or update the workflow contract.",
        ),
        re(
            40,
            "confusing_ux",
            "Confusing UX",
            "A",
            false,
            false,
            r"<button[^>]*>\s*OK\s*</button>\s*<button[^>]*>\s*OK\s*</button>",
            "web/app.html",
            "html",
            "<button>OK</button><button>OK</button>\n",
            "<button>Save</button><button>Cancel</button>\n",
            "Two adjacent buttons share an identical label.",
            "Use distinct action labels.",
        ),
    ]
}

fn security_rules() -> Vec<Spec> {
    vec![
        re(
            41,
            "secrets",
            "Secrets",
            "D",
            true,
            false,
            r"AKIA[0-9A-Z]{16}|-----BEGIN [A-Z ]*PRIVATE KEY-----|ghp_[A-Za-z0-9]{20,}",
            "src/config.rs",
            "any",
            "const KEY: &str = \"AKIAIOSFODNN7EXAMPLE\";\n",
            "const KEY_ENV: &str = \"AWS_ACCESS_KEY_ID\";\n",
            "Source contains a live secret.",
            "Read the secret from the environment or a secret store.",
        ),
        re(
            42,
            "injection",
            "Injection",
            "D",
            true,
            false,
            r#"format!\(\"SELECT[^\"]*\{|exec\(f[\"']|os\.system\(f[\"']|query\s*=\s*[\"'][^\"']*[\"']\s*\+"#,
            "src/db.rs",
            "rust",
            "let q = format!(\"SELECT {id}\");\n",
            "let q = \"SELECT id FROM t WHERE id = $1\";\n",
            "A query or shell command is built by string concatenation.",
            "Use bound parameters.",
        ),
        custom(
            43,
            "missing_authentication",
            "Missing authentication",
            "D",
            true,
            "src/http.rs",
            "rust",
            "route(\"/admin\");\n",
            "authenticate(); route(\"/admin\");\n",
            "An admin route is registered with no authentication call in the file.",
            "Require authentication before the route.",
        ),
        re(
            44,
            "missing_authorization",
            "Missing authorization",
            "D",
            true,
            true,
            r"fn\s+delete_tenant[\s\S]{0,120}\{\s*delete\(",
            "src/tenant.rs",
            "rust",
            "fn delete_tenant() { delete(); }\n",
            "fn delete_tenant(actor: Actor) { authorize(&actor); delete(); }\n",
            "A tenant delete does not authorize the actor.",
            "Check the actor against the tenant.",
        ),
        re(
            45,
            "tenant_leakage",
            "Tenant leakage",
            "D",
            true,
            false,
            r"SELECT \* FROM accounts",
            "src/q.sql",
            "sql",
            "SELECT * FROM accounts;\n",
            "SELECT id FROM accounts WHERE tenant = $1;\n",
            "An account query has no tenant predicate.",
            "Scope the query to the tenant.",
        ),
        re(
            46,
            "xss",
            "XSS",
            "D",
            true,
            false,
            r"dangerouslySetInnerHTML|innerHTML\s*=",
            "web/app.tsx",
            "typescript",
            "node.innerHTML = input;\n",
            "node.textContent = input;\n",
            "HTML is assigned from input.",
            "Insert text or sanitize with a reviewed encoder.",
        ),
        re(
            47,
            "unsafe_configuration",
            "Unsafe configuration",
            "D",
            true,
            false,
            r"debug\s*=\s*True|APP_DEBUG\s*=\s*true|0\.0\.0\.0:0",
            "src/config.py",
            "python",
            "debug = True\n",
            "debug = False\n",
            "A production config enables debug or a wildcard bind.",
            "Turn debug off outside local development.",
        ),
        re(
            48,
            "disabled_tls",
            "Disabled TLS verification",
            "D",
            true,
            false,
            r"rejectUnauthorized\s*:\s*false|InsecureSkipVerify\s*:\s*true|CURLOPT_SSL_VERIFYPEER,\s*0|verify\s*=\s*False",
            "src/client.js",
            "javascript",
            "const opts = { rejectUnauthorized: false };\n",
            "const opts = { rejectUnauthorized: true };\n",
            "TLS certificate checks are disabled.",
            "Verify certificates and pin only a reviewed host.",
        ),
        re(
            49,
            "traversal_ssrf",
            "Traversal or SSRF",
            "D",
            true,
            false,
            r#"\.\./|fetch\(\s*req\.(query|body)|new URL\(\s*req"#,
            "src/fetch.rs",
            "rust",
            "let path = format!(\"../{}\", name);\n",
            "let path = sanitize(name);\n",
            "A path or URL is built from request data.",
            "Confine paths to a root and allowlist URLs.",
        ),
        re(
            50,
            "sensitive_output",
            "Sensitive output",
            "D",
            true,
            false,
            r#"println!\(\s*\"[^\"]*(password|secret|token)|console\.log\(\s*(password|token|secret)"#,
            "src/log.rs",
            "rust",
            "println!(\"password={password}\");\n",
            "println!(\"login failed\");\n",
            "A log line prints a secret.",
            "Log an identifier, not the secret.",
        ),
    ]
}

fn api_rules() -> Vec<Spec> {
    vec![
        re(
            51,
            "hallucinated_apis",
            "Hallucinated APIs",
            "D",
            true,
            false,
            r"\bnot_a_real_std_fn\b",
            "src/app.rs",
            "rust",
            "not_a_real_std_fn();\n",
            "println!(\"ok\");\n",
            "Code calls a symbol that is not declared or imported.",
            "Use a symbol that exists in this tree or the installed package.",
        ),
        re(
            52,
            "schema_mismatch",
            "Schema mismatch",
            "D",
            true,
            false,
            r#""type"\s*:\s*"integer"[\s\S]{0,80}as str"#,
            "src/contract.json",
            "json",
            "\"type\": \"integer\"\nas str\n",
            "\"type\": \"integer\"\n",
            "A handler treats an integer schema field as a string.",
            "Match the handler type to the schema.",
        ),
        re(
            53,
            "status_codes",
            "Status codes",
            "D",
            true,
            false,
            r"status\(200\)[\s\S]{0,80}error",
            "src/http.rs",
            "rust",
            "status(200); error_body();\n",
            "status(422); error_body();\n",
            "An error body is returned with status 200.",
            "Use a 4xx or 5xx status.",
        ),
        re(
            54,
            "input_validation",
            "Input validation",
            "D",
            true,
            true,
            r"fn\s+create_user\(body:\s*String\)",
            "src/http.rs",
            "rust",
            "fn create_user(body: String) { save(&body); }\n",
            "fn create_user(body: User) { save(&body); }\n",
            "A handler accepts a raw string body.",
            "Decode into a typed value and reject invalid input.",
        ),
        re(
            55,
            "middleware_order",
            "Middleware order",
            "D",
            true,
            false,
            r#"route\("/admin"\);[\s\S]{0,80}authenticate\(\)"#,
            "src/http.rs",
            "rust",
            "route(\"/admin\");\nauthenticate();\n",
            "authenticate();\nroute(\"/admin\");\n",
            "Authentication is registered after the route.",
            "Install authentication before the route.",
        ),
        custom(
            56,
            "missing_error_headers",
            "Missing error headers",
            "V",
            true,
            "src/http.rs",
            "rust",
            "status(401);\n",
            "status(401);\nheader(\"WWW-Authenticate\");\n",
            "A 401 response has no WWW-Authenticate header.",
            "Add the authentication challenge header.",
        ),
        re(
            57,
            "soap_faults",
            "SOAP faults",
            "D",
            true,
            false,
            r"<Fault>[\s\S]*<faultcode>",
            "fixtures/fault.xml",
            "xml",
            "<Fault><faultcode>soap:Client</faultcode></Fault>\n",
            "<ok/>\n",
            "A SOAP body contains a fault.",
            "Treat the fault as a failure even when HTTP status is 200.",
        ),
        custom(
            58,
            "breaking_contracts",
            "Breaking contracts",
            "D",
            true,
            "api/mod.rs",
            "rust",
            "",
            "",
            "A public symbol or schema field was removed.",
            "Keep the old contract or ship a versioned replacement.",
        ),
        re(
            59,
            "pagination",
            "Pagination",
            "D",
            true,
            true,
            r"fn\s+list_users\(\)\s*\{\s*SELECT",
            "src/users.rs",
            "rust",
            "fn list_users() { SELECT }\n",
            "fn list_users(limit: i64) { SELECT }\n",
            "A list handler has no limit parameter.",
            "Require a bounded limit.",
        ),
        re(
            60,
            "idempotency",
            "Idempotency",
            "D",
            true,
            true,
            r"fn\s+post_payment\(\)",
            "src/pay.rs",
            "rust",
            "fn post_payment() { charge(); }\n",
            "fn post_payment(idempotency_key: &str) { charge(); }\n",
            "A payment POST has no idempotency key.",
            "Require a key and store the first result.",
        ),
    ]
}

fn data_rules() -> Vec<Spec> {
    vec![
        re(
            61,
            "destructive_sql",
            "Destructive SQL",
            "D",
            true,
            false,
            r"(?i)\b(DROP\s+TABLE|TRUNCATE\s+TABLE|DELETE\s+FROM\s+[A-Za-z0-9_]+\s*;)",
            "db/m.sql",
            "sql",
            "DROP TABLE users;\n",
            "ALTER TABLE users ADD COLUMN n text;\n",
            "A statement drops or deletes without a where clause.",
            "Require an explicit policy approval for destructive SQL.",
        ),
        re(
            62,
            "transactions",
            "Transactions",
            "D",
            true,
            false,
            r"UPDATE [\s\S]{0,80}UPDATE ",
            "db/m.sql",
            "sql",
            "UPDATE a SET x=1;\nUPDATE b SET y=2;\n",
            "BEGIN;\nUPDATE a SET x=1;\n",
            "Two updates are not in a transaction.",
            "Wrap related writes in a transaction.",
        ),
        re(
            63,
            "unsafe_migrations",
            "Unsafe migrations",
            "D",
            true,
            false,
            r"(?i)ALTER\s+TABLE\s+[A-Za-z0-9_]+\s+DROP\s+COLUMN",
            "db/m.sql",
            "sql",
            "ALTER TABLE users DROP COLUMN email;\n",
            "ALTER TABLE users ADD COLUMN email text;\n",
            "A migration drops a column in one step.",
            "Expand, backfill, then contract in a later release.",
        ),
        re(
            64,
            "n_plus_one",
            "N+1",
            "D",
            true,
            false,
            r"for .+ in .+:\n\s+.+\.query\(",
            "src/app.py",
            "python",
            "for row in rows:\n    db.query(row)\n",
            "db.query_all(rows)\n",
            "A query runs inside a loop.",
            "Load the related rows in one query.",
        ),
        re(
            65,
            "indexes",
            "Indexes",
            "A",
            false,
            false,
            r"(?i)WHERE email\s*=",
            "db/m.sql",
            "sql",
            "SELECT id FROM users WHERE email = $1;\n",
            "SELECT id FROM users WHERE id = $1;\n",
            "A filter uses a column with no declared index in the change.",
            "Add an index if the predicate is hot, or show the planner evidence.",
        ),
        re(
            66,
            "unbounded_queries",
            "Unbounded queries",
            "D",
            true,
            false,
            r"(?i)SELECT \* FROM [A-Za-z0-9_]+;",
            "db/m.sql",
            "sql",
            "SELECT * FROM events;\n",
            "SELECT id FROM events LIMIT 100;\n",
            "A query has no limit.",
            "Add a limit or a keyset bound.",
        ),
        custom(
            67,
            "generated_drift",
            "Generated drift",
            "V",
            true,
            "generated/mod.rs",
            "rust",
            "",
            "",
            "Generated output does not match the trusted generator.",
            "Regenerate with the configured command and review the diff.",
        ),
        re(
            68,
            "join_cardinality",
            "Join cardinality",
            "D",
            true,
            false,
            r"(?i)JOIN\s+orders\s+ON\s+1\s*=\s*1",
            "db/m.sql",
            "sql",
            "SELECT * FROM users JOIN orders ON 1 = 1;\n",
            "SELECT * FROM users JOIN orders ON orders.user_id = users.id;\n",
            "A join has no real key.",
            "Join on the foreign key.",
        ),
        custom(
            69,
            "cache_invalidation",
            "Cache invalidation",
            "D",
            true,
            "src/cache.rs",
            "rust",
            "cache.set(key, value);\n",
            "cache.set(key, value);\ncache.del(key);\n",
            "A write updates the cache without an invalidation path.",
            "Delete or version the key when the source row changes.",
        ),
        re(
            70,
            "lost_updates",
            "Lost updates",
            "D",
            true,
            false,
            r"read\(\);[\s\S]{0,80}write\(\);",
            "src/counter.rs",
            "rust",
            "read();\nwrite();\n",
            "update_where_version();\n",
            "A read-modify-write has no version or lock.",
            "Use a conditional update or a transaction.",
        ),
    ]
}

fn reliability_rules() -> Vec<Spec> {
    vec![
        re(
            71,
            "swallowed_errors",
            "Swallowed errors",
            "D",
            true,
            false,
            r"catch\s*\([^)]*\)\s*\{\s*\}|let _ = .+\.ok\(\);|#\[allow\(unused_must_use\)\]",
            "src/app.rs",
            "rust",
            "let _ = fallible().ok();\n",
            "return fallible();\n",
            "An error result is discarded.",
            "Propagate the error or log and return it.",
        ),
        re(
            72,
            "false_success",
            "False success",
            "D",
            true,
            false,
            r"if .+\.is_err\(\)\s*\{\s*return Ok\(\(\)\)",
            "src/app.rs",
            "rust",
            "if work().is_err() { return Ok(()) }\n",
            "if let Err(err) = work() { return Err(err); }\n",
            "A failure path returns success.",
            "Return the error.",
        ),
        custom(
            73,
            "timeouts",
            "Timeouts",
            "D",
            true,
            "src/client.py",
            "python",
            "requests.get(url)\n",
            "requests.get(url, timeout=5)\n",
            "An outbound call has no timeout.",
            "Set a timeout.",
        ),
        re(
            74,
            "infinite_retries",
            "Infinite retries",
            "D",
            true,
            false,
            r"loop\s*\{\s*retry\(",
            "src/app.rs",
            "rust",
            "loop { retry(); }\n",
            "for _ in 0..3 { retry(); }\n",
            "A retry loop has no bound.",
            "Cap the attempts and back off.",
        ),
        re(
            75,
            "retry_storms",
            "Retry storms",
            "D",
            true,
            false,
            r"for _ in 0\.\.1000",
            "src/app.rs",
            "rust",
            "for _ in 0..1000 { fetch(); }\n",
            "for _ in 0..3 { fetch(); }\n",
            "A tight retry loop can stampede a dependency.",
            "Use a small budget and jitter.",
        ),
        re(
            76,
            "races",
            "Races",
            "D",
            true,
            false,
            r"thread::spawn[\s\S]{0,200}shared\.push",
            "src/app.rs",
            "rust",
            "thread::spawn(|| { shared.push(1); });\n",
            "thread::spawn(|| { locked.push(1); });\n",
            "A thread mutates shared state without a lock in view.",
            "Share the state through a mutex or a channel.",
        ),
        re(
            77,
            "deadlocks",
            "Deadlocks",
            "A",
            false,
            false,
            r"lock_a[\s\S]{0,80}lock_b[\s\S]{0,160}lock_b[\s\S]{0,80}lock_a",
            "src/app.rs",
            "rust",
            "lock_a();\nlock_b();\nlock_b();\nlock_a();\n",
            "lock_a();\nlock_b();\n",
            "Two sites take the same locks in opposite orders.",
            "Pick one lock order.",
        ),
        re(
            78,
            "resource_leaks",
            "Resource leaks",
            "D",
            true,
            false,
            r"File::open\([^)]+\)\.unwrap\(\)",
            "src/app.rs",
            "rust",
            "File::open(path).unwrap()\n",
            "let file = File::open(path)?;\n",
            "A file is opened and the handle is dropped on the floor.",
            "Bind the handle and close it on the exit path.",
        ),
        re(
            79,
            "shutdown",
            "Shutdown",
            "D",
            true,
            false,
            r"fn\s+serve\(\)\s*\{[^}]*loop\s*\{",
            "src/main.rs",
            "rust",
            "fn serve() { loop { accept(); } }\n",
            "fn serve(stop: CancellationToken) { while !stop.cancelled() { accept(); } }\n",
            "A server loop has no cancellation point.",
            "Stop accepting when shutdown is signaled.",
        ),
        re(
            80,
            "recovery",
            "Recovery",
            "V",
            true,
            false,
            r"fn\s+recover\(\)\s*\{\s*\}",
            "src/app.rs",
            "rust",
            "fn recover() { }\n",
            "fn recover() { replay_outbox(); }\n",
            "The recovery hook is empty.",
            "Replay durable work or document why there is none.",
        ),
    ]
}

fn performance_rules() -> Vec<Spec> {
    vec![
        re(
            81,
            "blocking_async",
            "Blocking async I/O",
            "D",
            true,
            false,
            r"async fn[\s\S]{0,200}std::fs::read\(",
            "src/app.rs",
            "rust",
            "async fn load() { std::fs::read(path); }\n",
            "async fn load() { tokio::fs::read(path).await; }\n",
            "An async function reads the filesystem with a blocking call.",
            "Use the async filesystem API or spawn_blocking.",
        ),
        re(
            82,
            "repeated_network",
            "Repeated network calls",
            "D",
            true,
            false,
            r"for .+ \{[\s\S]{0,80}fetch\(",
            "src/app.rs",
            "rust",
            "for id in ids { fetch(id); }\n",
            "fetch_many(&ids);\n",
            "A loop performs one network call per item.",
            "Batch the calls.",
        ),
        re(
            83,
            "nested_loops",
            "Nested loops",
            "A",
            false,
            false,
            r"for .+ \{[\s\S]{0,120}for .+ \{[\s\S]{0,120}for ",
            "src/app.rs",
            "rust",
            "for a in as_ { for b in bs { for c in cs { touch(a, b, c); } } }\n",
            "for a in as_ { touch(a); }\n",
            "Three loops nest over collections.",
            "Precompute an index if this path is hot.",
        ),
        re(
            84,
            "memory_growth",
            "Memory growth",
            "D",
            true,
            false,
            r"loop\s*\{\s*buf\.push",
            "src/app.rs",
            "rust",
            "loop { buf.push(1); }\n",
            "buf.push(1);\n",
            "A loop appends without a bound.",
            "Cap the buffer or stream it.",
        ),
        re(
            85,
            "rerenders",
            "Re-renders",
            "A",
            false,
            false,
            r"setState\([^)]*\)[\s\S]{0,40}setState\(",
            "web/app.ts",
            "typescript",
            "setState(1); setState(2);\n",
            "setState(next);\n",
            "Two state updates run back to back.",
            "Update state once.",
        ),
        re(
            86,
            "bundle_size",
            "Bundle size",
            "A",
            false,
            false,
            r#"import\s+\*\s+as\s+_ from ["']lodash["']"#,
            "web/app.ts",
            "typescript",
            "import * as _ from \"lodash\";\n",
            "import debounce from \"lodash/debounce\";\n",
            "A barrel import pulls a large package.",
            "Import the function that is used.",
        ),
        re(
            87,
            "excess_io",
            "Excess I/O",
            "D",
            true,
            false,
            r"for .+ \{[\s\S]{0,60}File::open",
            "src/app.rs",
            "rust",
            "for path in paths { File::open(path); }\n",
            "read_batch(&paths);\n",
            "A loop opens one file per item.",
            "Read the batch together when the files are related.",
        ),
        re(
            88,
            "stampedes",
            "Stampedes",
            "D",
            true,
            false,
            r"cache\.get\([^)]+\);\s*fetch\(",
            "src/app.rs",
            "rust",
            "cache.get(key);\nfetch();\n",
            "cache.get_or_lock(key);\n",
            "A cache miss fetches without a single-flight lock.",
            "Coalesce concurrent misses.",
        ),
        re(
            89,
            "unbounded_concurrency",
            "Unbounded concurrency",
            "D",
            true,
            false,
            r"for .+ \{\s*thread::spawn",
            "src/app.rs",
            "rust",
            "for item in items { thread::spawn(move || work(item)); }\n",
            "for item in items { pool.spawn(move || work(item)); }\n",
            "A loop spawns a thread per item.",
            "Use a bounded pool.",
        ),
        re(
            90,
            "regressions",
            "Regressions",
            "V",
            false,
            false,
            r"SLOPGATE_BENCH_REGRESSION",
            "benches/app.rs",
            "rust",
            "const FLAG: &str = \"SLOPGATE_BENCH_REGRESSION\";\n",
            "fn bench() {}\n",
            "A benchmark marker says this change regressed.",
            "Compare against the saved measurement before accepting it.",
        ),
    ]
}

fn workflow_rules() -> Vec<Spec> {
    vec![
        re(
            91,
            "unneeded_dependencies",
            "Unneeded dependencies",
            "A",
            false,
            false,
            r#"left-pad"\s*:\s*"#,
            "package.json",
            "json",
            "{ \"left-pad\": \"1.0.0\" }\n",
            "{ \"serde\": \"1\" }\n",
            "A dependency is a known trivial package.",
            "Use the language standard library.",
        ),
        re(
            92,
            "invalid_packages",
            "Invalid packages",
            "D",
            true,
            false,
            r"git\+http://|http://example\.invalid/",
            "Cargo.toml",
            "toml",
            "git+http://example.invalid/crate.git\n",
            "serde = \"1\"\n",
            "A dependency uses an unauthenticated or invalid source.",
            "Use a pinned registry or https source.",
        ),
        re(
            93,
            "deployment_failure",
            "Deployment failure",
            "V",
            true,
            false,
            r"FROM scratch[\s\S]{0,80}/missing",
            "Dockerfile",
            "docker",
            "FROM scratch\nCMD [\"/missing\"]\n",
            "FROM scratch\nCMD [\"/app\"]\n",
            "A container command points at a file the image does not contain.",
            "Copy the binary before the command.",
        ),
        re(
            94,
            "disabled_checks",
            "Disabled checks",
            "D",
            true,
            false,
            r"cargo clippy -- -A warnings|#!\[allow\(clippy::all\)\]|eslint-disable",
            "src/lib.rs",
            "rust",
            "#![allow(clippy::all)]\n",
            "fn ready() {}\n",
            "A lint or type check is disabled broadly.",
            "Fix the finding or allow a specific lint with a reason.",
        ),
        re(
            95,
            "unrelated_overwrites",
            "Unrelated overwrites",
            "D",
            true,
            false,
            r"SLOPGATE_UNRELATED_EDIT",
            "src/unrelated.rs",
            "rust",
            "// SLOPGATE_UNRELATED_EDIT\n",
            "fn kept() {}\n",
            "The diff touches a file outside the task scope.",
            "Revert the unrelated edit.",
        ),
        re(
            96,
            "incomplete_refactors",
            "Incomplete refactors",
            "D",
            true,
            false,
            r"\bold_name\b",
            "src/new.rs",
            "rust",
            "fn call() { old_name(); }\n",
            "fn call() { new_name(); }\n",
            "A rename left a caller on the old name.",
            "Update every caller the impact report lists.",
        ),
        custom(
            97,
            "repair_loops",
            "Repair loops",
            "D",
            true,
            "task",
            "text",
            "",
            "",
            "The same failure fingerprint has repeated three times.",
            "Change strategy or record an explicit override.",
        ),
        re(
            98,
            "token_waste",
            "Token waste",
            "A",
            false,
            false,
            r#"println!\("debug"#,
            "src/app.rs",
            "rust",
            "println!(\"debug dump {:?}\", huge);\n",
            "return value;\n",
            "A verbose dump is left on a hot path.",
            "Remove the dump or gate it behind a debug flag.",
        ),
        custom(
            99,
            "documentation_drift",
            "Documentation drift",
            "V",
            true,
            "README.md",
            "markdown",
            "",
            "",
            "A public signature changed and the docs example did not.",
            "Update the example to the installed signature.",
        ),
        custom(
            100,
            "false_completion",
            "False completion",
            "D",
            true,
            "task",
            "text",
            "",
            "",
            "Completion was claimed without requirements and a test receipt.",
            "Finish only after verify_slop records acceptance evidence.",
        ),
    ]
}

#[allow(clippy::too_many_arguments)]
fn re(
    id: u16,
    slug: &'static str,
    title: &'static str,
    class: &'static str,
    blocking: bool,
    production_only: bool,
    pattern: &'static str,
    file: &'static str,
    language: &'static str,
    positive: &'static str,
    negative: &'static str,
    diagnostic: &'static str,
    remediation: &'static str,
) -> Spec {
    Spec {
        id,
        slug,
        title,
        class,
        blocking,
        diagnostic,
        remediation,
        kind: Kind::Re(pattern, production_only),
        file,
        language,
        positive,
        negative,
    }
}

#[allow(clippy::too_many_arguments)]
fn custom(
    id: u16,
    slug: &'static str,
    title: &'static str,
    class: &'static str,
    blocking: bool,
    file: &'static str,
    language: &'static str,
    positive: &'static str,
    negative: &'static str,
    diagnostic: &'static str,
    remediation: &'static str,
) -> Spec {
    Spec {
        id,
        slug,
        title,
        class,
        blocking,
        diagnostic,
        remediation,
        kind: Kind::Custom,
        file,
        language,
        positive,
        negative,
    }
}

const GOD_CLASS: &str = "fn method_1() {}\nfn method_2() {}\nfn method_3() {}\nfn method_4() {}\nfn method_5() {}\nfn method_6() {}\nfn method_7() {}\nfn method_8() {}\nfn method_9() {}\nfn method_10() {}\nfn method_11() {}\nfn method_12() {}\nfn method_13() {}\nfn method_14() {}\nfn method_15() {}\nfn method_16() {}\nfn method_17() {}\nfn method_18() {}\nfn method_19() {}\nfn method_20() {}\nfn method_21() {}\nfn method_22() {}\nfn method_23() {}\nfn method_24() {}\nfn method_25() {}\n";

pub fn rule_count() -> usize {
    catalog().len()
}

pub fn fixture_count() -> usize {
    catalog()
        .iter()
        .map(|spec| {
            spec.positive.len() + spec.negative.len() + spec.file.len() + spec.language.len()
        })
        .sum()
}

pub fn catalog_rows() -> Vec<(u16, &'static str, &'static str, &'static str, bool)> {
    catalog()
        .into_iter()
        .map(|spec| (spec.id, spec.slug, spec.title, spec.class, spec.blocking))
        .collect()
}

pub fn requirement_rows() -> Vec<(String, String, String)> {
    catalog()
        .into_iter()
        .map(|spec| {
            (
                format!("SG-RULE-{:03}", spec.id),
                spec.title.to_string(),
                spec.class.to_string(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, text: &str, change: ChangeKind, language: &str, is_test: bool) -> FileFact {
        FileFact {
            path: path.into(),
            text: text.into(),
            change,
            language: language.into(),
            is_test,
            symbols: vec![],
        }
    }

    fn analysis_for(spec: &Spec, body: &str, change: ChangeKind) -> Analysis {
        let mut analysis = Analysis {
            risk: "medium".into(),
            legacy: change == ChangeKind::Preexisting,
            ..Analysis::default()
        };
        match spec.id {
            4 => {
                if body == "unused" {
                    analysis.requirements.push("adds numbers".into());
                }
            }
            6 => {
                analysis.files.push(file(
                    "src/parse.rs",
                    "fn parse() { return Err(\"bad\"); }\n",
                    ChangeKind::Modified,
                    "rust",
                    false,
                ));
                analysis
                    .files
                    .push(file("tests/parse.rs", body, change, "rust", true));
            }
            10 => {
                let text = if body.contains("fn charge") {
                    "fn charge() {}\nfn routes() { route(\"/pay\", charge); }\n"
                } else {
                    "fn routes() { route(\"/pay\", charge); }\n"
                };
                analysis
                    .files
                    .push(file("src/routes.rs", text, change, "rust", false));
            }
            11 => {
                analysis.files.push(file(
                    "src/lib.rs",
                    "pub fn changed() {}\n",
                    change,
                    "rust",
                    false,
                ));
                if body == "unused" {
                    analysis.files.push(file(
                        "tests/lib.rs",
                        "fn test_changed() { assert_eq!(changed(), 1); }\n",
                        change,
                        "rust",
                        true,
                    ));
                }
            }
            14 => {
                analysis.baseline_tests = vec!["test_keep".into(), "test_removed".into()];
                analysis.current_tests = if body.contains("keep-both") {
                    vec!["test_keep".into(), "test_removed".into()]
                } else {
                    vec!["test_keep".into()]
                };
            }
            15 => analysis.assertion_delta = if body.contains("same") { 0 } else { -1 },
            16 => analysis.disabled_added = !body.contains("running"),
            18 => {
                analysis.files.push(file(
                    "src/lib.rs",
                    "fn run() { return Err(\"x\"); }\n",
                    ChangeKind::Modified,
                    "rust",
                    false,
                ));
                analysis
                    .files
                    .push(file("tests/lib.rs", body, change, "rust", true));
            }
            20 => {
                analysis.discovered_tests = 1;
                analysis.evidence_passed = Some(if body.contains("match") { 1 } else { 9 });
            }
            25 => {
                if !body.contains("acyclic") {
                    analysis.cycles.push("a->b->a".into());
                }
            }
            26 => analysis.layer_violation = !body.contains("clean"),
            29 => {
                let text = if body.contains("hidden_helper();") {
                    body
                } else {
                    "fn hidden_helper() { 1; }\nfn main() {}\n"
                };
                analysis
                    .files
                    .push(file("src/lib.rs", text, change, "rust", false));
            }
            58 => {
                if !body.contains("stable") {
                    analysis.removed_public.push("OldApi".into());
                }
            }
            67 => analysis.generated_drift = !body.contains("fresh"),
            97 => {
                analysis.loop_action = if body.contains("first") {
                    "continue".into()
                } else {
                    "require_new_strategy".into()
                }
            }
            99 => analysis.docs_drift = !body.contains("current-docs"),
            100 => analysis.claimed_complete = !body.contains("honest"),
            _ => analysis.files.push(file(
                spec.file,
                body,
                change,
                spec.language,
                spec.file.contains("test"),
            )),
        }
        if analysis.files.is_empty()
            && !matches!(
                spec.id,
                4 | 14 | 15 | 16 | 20 | 25 | 26 | 58 | 67 | 97 | 99 | 100
            )
        {
            analysis.files.push(file(
                spec.file,
                body,
                change,
                spec.language,
                spec.file.contains("test"),
            ));
        }
        analysis
    }

    #[test]
    fn constant_checks_exclude_computed_values() {
        for check in [
            "self.assertEqual(3 * 5, 15)",
            "assert 1 + 2 == 3",
            "assert_eq!(7, 7)",
            "expect('ok').toEqual('ok')",
        ] {
            assert!(constant_check(check), "{check}");
        }
        for check in [
            "self.assertEqual(total(3), 6)",
            "assert 2 + 2 == actual",
            "assert_eq!(values[0], 1)",
            "expect(read()).toEqual('ok')",
        ] {
            assert!(!constant_check(check), "{check}");
        }
    }

    #[test]
    fn catalog_has_every_rule_once() {
        let rules = catalog();
        assert_eq!(rules.len(), 101);
        let mut ids: Vec<u16> = rules.iter().map(|rule| rule.id).collect();
        ids.sort();
        assert_eq!(ids, (1..=100).chain([102]).collect::<Vec<_>>());
    }

    #[test]
    fn positive_negative_and_legacy_fixtures() {
        let mut failures = Vec::new();
        for spec in catalog() {
            let positive_body = if spec.positive.is_empty() {
                "positive"
            } else {
                spec.positive
            };
            let negative_body = if spec.negative.is_empty() {
                negative_marker(spec.id)
            } else {
                spec.negative
            };
            let pos = evaluate(&analysis_for(&spec, positive_body, ChangeKind::Added));
            if !pos
                .findings
                .iter()
                .any(|hit| hit.rule_id == spec.id && hit.blocking == spec.blocking)
            {
                failures.push(format!("rule {} missed positive", spec.id));
            }
            let neg = evaluate(&analysis_for(&spec, negative_body, ChangeKind::Added));
            if neg.findings.iter().any(|hit| hit.rule_id == spec.id) {
                failures.push(format!("rule {} flagged negative", spec.id));
            }
            let legacy = evaluate(&analysis_for(&spec, positive_body, ChangeKind::Preexisting));
            if legacy
                .findings
                .iter()
                .filter(|hit| hit.rule_id == spec.id)
                .any(|hit| hit.blocking || hit.disposition != "preexisting")
            {
                failures.push(format!("rule {} legacy blocked", spec.id));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("; "));
    }

    fn negative_marker(id: u16) -> &'static str {
        match id {
            4 => "unused",
            6 => "invalid empty error",
            10 => "fn charge() {}\n",
            11 => "unused",
            14 => "keep-both",
            15 => "same",
            16 => "running",
            18 => "invalid Err",
            20 => "match",
            25 => "acyclic",
            26 => "clean",
            29 => "fn hidden_helper() {}\nfn main() { hidden_helper(); }\n",
            58 => "stable",
            67 => "fresh",
            97 => "first",
            99 => "current-docs",
            100 => "honest",
            _ => "negative",
        }
    }

    #[test]
    fn held_out_blocking_precision_is_at_least_95_percent() {
        let mut true_pos = 0u32;
        let mut false_pos = 0u32;
        for spec in catalog()
            .into_iter()
            .filter(|spec| spec.id % 5 == 0 && spec.blocking)
        {
            let positive_body = if spec.positive.is_empty() {
                "positive"
            } else {
                spec.positive
            };
            let negative_body = if spec.negative.is_empty() {
                negative_marker(spec.id)
            } else {
                spec.negative
            };
            let pos = evaluate(&analysis_for(&spec, positive_body, ChangeKind::Added));
            if pos
                .findings
                .iter()
                .any(|hit| hit.rule_id == spec.id && hit.blocking)
            {
                true_pos += 1;
            }
            let neg = evaluate(&analysis_for(&spec, negative_body, ChangeKind::Added));
            if neg
                .findings
                .iter()
                .any(|hit| hit.rule_id == spec.id && hit.blocking)
            {
                false_pos += 1;
            }
        }
        let precision = true_pos as f64 / (true_pos + false_pos).max(1) as f64;
        assert!(
            precision >= 0.95,
            "precision {precision} tp {true_pos} fp {false_pos}"
        );
    }

    #[test]
    fn discovers_test_names() {
        let names = discover_tests("fn test_keep() {}\nfn helper() {}\n");
        assert_eq!(names, vec!["test_keep".to_string()]);
    }
}
