//! Bounded Python repair guidance. No examples are executed and no file excerpts
//! are returned from outside the requested scope.
use crate::engine::Engine;
use regex::Regex;
use std::sync::LazyLock;

fn casing(engine: &Engine, source: &str) -> Option<&'static str> {
    static IMPORT: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?m)^from ([A-Za-z_]\w*) import ([A-Za-z_]\w*)[ \t]*\r?$").ok()
    });
    let import_pattern = IMPORT.as_ref()?;
    static RETURN: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"^return\s+([A-Za-z_]\w*)\s*(?:\.strip\(\))?\.(upper|lower|casefold)\(\)\s*$")
            .ok()
    });
    let return_pattern = RETURN.as_ref()?;
    for import in import_pattern.captures_iter(source).take(4) {
        let name = &import[2];
        if !source.contains(&format!("{name}(")) {
            continue;
        }
        let module = format!("{}.py", &import[1]);
        let Ok(page) = engine.inspect_page(&module, None, Some(40), None, false, None, 1600) else {
            continue;
        };
        let mut lines = page["text"].as_str().unwrap_or_default().lines();
        while let Some(line) = lines.next() {
            let Some(param) = line
                .strip_prefix(&format!("def {name}("))
                .and_then(|l| l.strip_suffix("):"))
            else {
                continue;
            };
            let Some(result) = lines.next().and_then(|l| return_pattern.captures(l.trim())) else {
                continue;
            };
            if &result[1] == param {
                return Some(match &result[2] {
                    "upper" => "uppercase",
                    "lower" => "lowercase",
                    _ => "case-folded",
                });
            }
        }
    }
    None
}

// Locate the production entry point, never the test or the database driver.
// Only return a validated identifier from a simple Python function definition.
fn insert_function(source: &str) -> Option<&str> {
    static DEF: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"^def ([A-Za-z_][A-Za-z0-9_]{0,79})\(").ok());
    let def_pattern = DEF.as_ref()?;
    let mut function = None;
    for line in source.lines() {
        if line.starts_with(|c: char| !c.is_whitespace()) && !line.starts_with('#') {
            function = def_pattern
                .captures(line)
                .and_then(|m| m.get(1))
                .map(|m| m.as_str());
        } else if !line.trim_start().starts_with('#')
            && line.to_ascii_lowercase().contains("insert ")
        {
            return function;
        }
    }
    None
}

// Compute a counterexample to the assumption that percent encoding preserves
// lexical order. The same witness applies to path segments and query fields.
fn percent_encode(value: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            write!(out, "%{byte:02X}").expect("string write");
        }
    }
    out
}

pub(crate) fn ordering_example() -> &'static str {
    static EXAMPLE: LazyLock<String> = LazyLock::new(|| {
        let samples = [" ", "%", "/", "b", "~", "\u{e9}", "\u{3bb}"];
        for &a in &samples {
            for &b in &samples {
                if a.is_ascii() && !b.is_ascii() && a < b && percent_encode(a) > percent_encode(b) {
                    return format!("Use the SAME key twice with raw values '{a}' and '{b}'. Raw '{a}' sorts first, but encoded '{}' sorts before '{}'. Assert that exact reversed order. Two ASCII inputs already in the same order cannot distinguish the bug.",percent_encode(b),percent_encode(a));
                }
            }
        }
        "Find a pair with inverted ordering after encoding.".to_owned()
    });
    EXAMPLE.as_str()
}

pub(crate) fn guidance(engine: &Engine, source: &str, tests: &str) -> String {
    let mut notes = Vec::new();
    if (source.contains(".get(") || source.contains(".lookup(")) && source.contains("from ") {
        if let Some(case) = casing(engine, source) {
            let example = if case == "uppercase" {
                "'ex' -> 'EX'"
            } else {
                "'EX' -> 'ex'"
            };
            notes.push(format!("The imported helper returns {case} strings. Use {case} keys in stored dictionaries and expected state. Raw input may differ ({example}). Check fixtures before changing production behavior."));
        }
    }
    let sql = source.to_ascii_lowercase();
    if sql.contains("insert ") && sql.contains("create table") && source.contains(".execute(") {
        let entry = insert_function(source).unwrap_or("the production insert function");
        if sql.contains("not null") {
            notes.push(format!("Exercise {entry} inside assertRaises(sqlite3.IntegrityError) with fresh keys and None for a NOT NULL field. Direct db.execute only tests SQLite and misses error suppression in {entry}."));
        }
        notes.push("Assert the stored value after a duplicate with a different payload. Register unlink first and addCleanup(connection.close) on every connection before asserting.".into());
        if tests.contains("unlink(") && !tests.contains("addCleanup(") {
            notes.push("Cleanup risk: unlink can mask the original assertion while handles are open. Use contextlib.closing for every connection before deleting the file.".into());
        }
    }
    if (source.contains(".isdecimal(") || source.contains(".isdigit(")) && source.contains("int(") {
        notes.push("Unsigned decimal syntax includes zero. Unless the contract requires strictly positive input, assert that 0 stays 0 with a positive default and cap. For capped values a huge valid digit string returns the cap even if the default is smaller. Avoid arbitrary digit cutoffs. Strip leading zeros and compare digit length against the cap before int(). Test over 4300 digits with default BELOW cap, long zero padding, and malformed input with default ABOVE cap.".into());
    }
    if source.contains("urllib.parse") && (source.contains("quote") || source.contains("urlencode"))
    {
        notes.push(format!("For RFC 3986 ordering, sort after encoding. ASCII letters, digits and -._~ remain literal even with safe=''. {}",ordering_example()));
    }
    if source.contains("sorted(") && source.contains("max(") && source.contains(".append(") {
        notes.push("Exercise degenerate inputs in isolation. Inside a larger merged range an invalid retained item can disappear and make a bad test pass.".into());
    }
    if source.contains("Decimal(") && source.contains("is_finite(") {
        notes.push("Use decimal strings for malformed and nonfinite cases when the API accepts strings. Avoid asserting behavior outside the stated input domain.".into());
    }
    notes.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn derives_case_from_current_helper_without_returning_its_source() {
        let t = tempfile::tempdir().unwrap();
        let engine = Engine::open(t.path().to_owned()).unwrap();
        let src = "from labels import clean\nvalue = record.get(clean(tag))";
        assert!(guidance(&engine, src, "").is_empty());
        let file = t.path().join("labels.py");
        for (method, expected) in [
            ("upper", "uppercase"),
            ("lower", "lowercase"),
            ("casefold", "case-folded"),
        ] {
            std::fs::write(
                &file,
                format!("def clean(tag):\n    return tag.strip().{method}()\n# private note"),
            )
            .unwrap();
            let note = guidance(&engine, src, "");
            assert!(note.contains(expected) && !note.contains("private note"));
        }
        std::fs::write(file, "def clean(tag):\n    return other.upper()").unwrap();
        assert!(guidance(&engine, src, "").is_empty());
    }
    #[test]
    fn points_constraint_tests_to_the_application() {
        let t = tempfile::tempdir().unwrap();
        let engine = Engine::open(t.path().to_owned()).unwrap();
        let code="def create(c):\n    c.execute('CREATE TABLE log(body TEXT NOT NULL)')\ndef store(c,text):\n    c.execute('INSERT INTO log VALUES (?)',(text,))";
        let note = guidance(&engine, code, "");
        assert!(note.contains("Exercise store inside assertRaises") && note.contains("None"));
        assert!(insert_function("def first():\n    pass\nsql='INSERT INTO t'").is_none());
        assert!(insert_function("def first():\n    # INSERT INTO t\n    pass").is_none());
    }
    #[test]
    fn witness_reverses_order_and_escapes_utf8() {
        assert_eq!(percent_encode("a-._~ %/"), "a-._~%20%25%2F");
        assert_eq!(percent_encode("\u{e9}"), "%C3%A9");
        assert!(percent_encode("b") > percent_encode("\u{e9}"));
        assert!(ordering_example().contains("%C3%A9"));
    }
    #[test]
    fn url_advice_preserves_unreserved_characters() {
        let t = tempfile::tempdir().unwrap();
        let engine = Engine::open(t.path().to_owned()).unwrap();
        let note = guidance(&engine, "from urllib.parse import quote", "");
        assert!(note.contains("-._~") && note.contains("reversed order"));
        assert!(guidance(&engine, "def quote(text): return text", "").is_empty());
    }
    #[test]
    fn cleanup_and_boundary_advice_is_specific() {
        let t = tempfile::tempdir().unwrap();
        let engine = Engine::open(t.path().to_owned()).unwrap();
        let sql =
            "db.execute('CREATE TABLE events(id)')\ndb.execute('INSERT INTO events values (?)')";
        assert!(guidance(&engine, sql, "os.unlink(path)").contains("Cleanup risk"));
        assert!(!guidance(&engine, sql, "self.addCleanup(os.unlink,path)").contains("Cleanup risk"));
        assert!(guidance(&engine, "if n.isdecimal(): return int(n)", "").contains("zero"));
        assert!(guidance(&engine, "def size(n): return n", "").is_empty());
    }
}
