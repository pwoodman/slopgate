//! Static review hints. These are never used to satisfy the execution gate.
use super::{code_only, constant_assertion, language, parse_review, LazyLock, Path, Regex};
use serde::Serialize;

#[derive(Serialize)]
pub(crate) struct TestQuality {
    pub score: u8,
    pub max_score: u8,
    pub concerns: Vec<&'static str>,
    #[serde(skip)]
    pub constant_line: Option<usize>,
}

impl TestQuality {
    pub fn needs_review(&self) -> bool {
        self.constant_line.is_some()
            || self.concerns.contains(&"multiple_mocks")
            || self.concerns.contains(&"source_inspection")
    }
}

pub(crate) fn assess(
    file: &Path,
    source: &str,
    parsed: Option<&tree_sitter::Tree>,
) -> Option<TestQuality> {
    static BOUNDARY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|[^a-z])(?:invalid|empty|missing|negative|denied|rejects?|boundary|overflow|underflow|error|raises|throws|assertRaises|assertThrows|toThrow|should_panic)(?:[^a-z]|$)")
            .expect("boundary marker")
    });
    static MOCK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(?:Mock|MagicMock|AsyncMock|patch|mock|spyOn|mockImplementation|mockReturnValue|mockResolvedValue)\s*\(")
            .expect("mock marker")
    });
    static READ: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\b(?:getsource|read_text|readFileSync|read_to_string|include_str!|ReadAllText)\s*\(",
        )
        .expect("source inspection marker")
    });
    let lang = language(file);
    if !matches!(
        lang,
        "python" | "javascript" | "typescript" | "tsx" | "rust"
    ) {
        return None;
    }
    let owned;
    let tree = match parsed {
        Some(tree) => tree,
        None => {
            owned = parse_review(lang, source)?;
            &owned
        }
    };
    if tree.root_node().has_error() {
        return None;
    }
    let code = code_only(tree, source);
    let constant_line = constant_assertion(&code);
    let mut concerns = Vec::new();
    let mut substantive = false;
    for (raw, masked) in source.lines().zip(code.lines()) {
        if crate::rules::assertion_count(masked) > 0
            && constant_assertion(masked).is_none()
            && !crate::rules::trivial_assertion(raw.trim().trim_end_matches(';'))
            && !crate::rules::trivial_assertion(masked.trim().trim_end_matches(';'))
        {
            substantive = true;
            break;
        }
    }
    if !substantive {
        concerns.push("no_recognized_behavior_assertion");
    }
    if !BOUNDARY.is_match(&code) {
        concerns.push("no_boundary_or_failure_marker");
    }
    if MOCK.find_iter(&code).take(3).count() == 3 {
        concerns.push("multiple_mocks");
    }
    if READ.is_match(&code) {
        concerns.push("source_inspection");
    }
    if crate::rules::disabled_count(&code) > 0 {
        concerns.push("disabled_cases");
    }
    let score = if substantive {
        5 - concerns.len() as u8
    } else {
        0
    };
    Some(TestQuality {
        score,
        max_score: 5,
        concerns,
        constant_line,
    })
}

#[derive(Serialize)]
pub(crate) struct Operation {
    kind: &'static str,
    line: usize,
}

// Preserve newlines while hiding common SQL comments and quoted values.
fn mask_sql(source: &str) -> String {
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)--[^\n]*|/\*.*?(?:\*/|\z)|'(?:''|[^'])*(?:'|\z)|"(?:""|[^"])*(?:"|\z)|\$\$.*?(?:\$\$|\z)"#)
            .expect("SQL token mask")
    });
    let mut bytes = source.as_bytes().to_vec();
    for span in QUOTED.find_iter(source) {
        for byte in &mut bytes[span.range()] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    }
    String::from_utf8(bytes).expect("masked complete UTF-8 spans")
}

pub(crate) fn supported(file: &Path) -> bool {
    matches!(
        language(file),
        "sql" | "python" | "rust" | "javascript" | "typescript" | "tsx" | "java" | "csharp" | "go"
    )
}

/// None means that parsing was unavailable. A match is in the current file,
/// and may predate the task. Do not infer that an operation was executed.
pub(crate) fn operations(file: &Path, source: &str) -> Option<Vec<Operation>> {
    static SQL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:(?P<drop>DROP\s+(?:TABLE|DATABASE|SCHEMA|COLUMN|INDEX))|(?P<truncate>TRUNCATE)|DELETE\s+FROM)\b")
            .expect("SQL operations")
    });
    static CALL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(?:(?P<bulk>deleteMany|delete_many|delete_all|deleteAll)|(?P<tree>shutil\.rmtree|remove_dir_all|os\.RemoveAll|Directory\.Delete)|fs\.(?:promises\.)?(?:rmSync|rm|unlinkSync|unlink)|os\.(?:unlink|remove)|remove_file|File\.Delete|Files\.delete)\s*\(")
            .expect("deletion calls")
    });
    let lang = language(file);
    let sql = lang == "sql";
    let pattern = if sql { &*SQL } else { &*CALL };
    if !pattern.is_match(source) && !sql {
        return Some(Vec::new());
    }
    let code = if sql {
        mask_sql(source)
    } else {
        let tree = parse_review(lang, source)?;
        if tree.root_node().has_error() {
            return None;
        }
        code_only(&tree, source)
    };
    let mut hits = Vec::new();
    for hit in pattern.captures_iter(&code).take(3) {
        let kind = if hit.name("drop").is_some() {
            "sql_drop"
        } else if hit.name("truncate").is_some() {
            "sql_truncate"
        } else if sql {
            "sql_delete"
        } else if hit.name("bulk").is_some() {
            "bulk_delete"
        } else if hit.name("tree").is_some() {
            "directory_delete"
        } else {
            "filesystem_delete"
        };
        let line = 1 + code[..hit.get(0)?.start()]
            .bytes()
            .filter(|b| *b == b'\n')
            .count();
        hits.push(Operation { kind, line });
    }
    Some(hits)
}
