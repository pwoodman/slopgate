use slopgate::{index, parse, profiles, syntax};
use std::{fs, path::Path};
#[test]
fn declaration_can_be_located_in_each_language() {
    let samples = [
        "export function double(x) { return x * 2; }",
        "def double(x): return x * 2",
        "export function double(x:number):number { return x*2; }",
        "public static int double(int x) { return x*2; }",
        "public static int double(int x) { return x*2; }",
        "int double(int x) { return x*2; }",
        "int double(int x) { return x*2; }",
        "pub fn double(x:i32)->i32{x*2}",
        "function double($x) {return $x*2;}",
        "func double(x int) int {return x*2}",
        "fun double(x:Int) = x*2",
        "function double(x) return x*2 end",
        "double:\n add eax, eax\n ret",
        "func double(_ x:Int) -> Int { x*2 }",
        "def double(x)\n x * 2\nend",
        "int double(int x) => x*2;",
        "double <- function(x) x*2",
        "double = x: x * 2;",
        "func double(x):\n    return x*2",
        "Public Function double(x As Integer) As Integer",
        "Public Function double(x As Integer) As Integer",
        "def double(x) { x*2 }",
        "sub double { 2 * shift }",
        "function y = double(x)\ny = 2*x;\nend",
        "pub fn double(x:i32) i32 {return x*2;}",
        "(defun double (x) (* 2 x))",
        "def double(x), do: x * 2",
        "- (int)double:(int)x {return x*2;}",
        "double :: Int -> Int\ndouble x = x * 2",
        "def double(x:Int):Int = x*2",
        "function double { param($x) $x*2 }",
        ":double",
        "double() { echo 2; }",
        "#!/bin/sh\ndouble() { echo 2; }",
        "double() { echo 2; }",
        "function double\n echo 2\nend",
    ];
    let mut missed = vec![];
    for (p, source) in profiles::LANGUAGES.iter().zip(samples) {
        let path = format!("sample.{}", p.sample);
        let source = source.replace("double", "scale_value");
        let parsed = parse::extract(Path::new(&path), &source);
        if parsed.language != p.language || !parsed.symbols.iter().any(|s| s.name == "scale_value")
        {
            missed.push((p.language, parsed.language, parsed.exports));
        }
    }
    assert!(missed.is_empty(), "{missed:?}");
}
#[test]
fn ten_grammars_report_parse_and_keep_native_status_separate() {
    for (d, text) in syntax::DIALECTS.iter().zip([
        "SELECT $$a;b$$ AS s;",
        "SELECT [a;b] FROM t;",
        "SELECT `foo;bar` FROM t;",
        "SELECT TOP 1 [a;b] FROM t;\nGO\n",
        "SELECT 1;",
        "SELECT 1 FROM dual;\n/\n",
        "SELECT x FROM UNNEST([1, 2]) AS x;",
        "SELECT [1,2,3] AS items;",
        "SELECT 1;",
        "SELECT 1 AS n;",
    ]) {
        let r = syntax::sql(text, Some(d)).unwrap();
        assert_eq!(r["count"], 1, "{r}");
        assert_eq!(r["parsed"], 1, "{r}");
        assert_eq!(r["native_status"], "UNVERIFIED");
        let bad = syntax::sql("SELECT * FROM ;", Some(d)).unwrap();
        assert_eq!(bad["parsed"], 0, "{d}");
    }
    assert!(syntax::sql("SELECT 1", Some("made_up")).is_err());
    let sql = "-- DROP TABLE t;\nSELECT 'TRUNCATE TABLE t;'; /* where */ UPDATE t SET x=' WHERE ';";
    let result = syntax::sql(sql, Some("sqlite")).unwrap();
    assert_eq!(
        result["risks"],
        serde_json::json!([{"statement":2,"risk":"destructive_or_unbounded"}])
    );
    assert_eq!(
        syntax::split(
            "DELIMITER //\nCREATE PROCEDURE p() BEGIN SELECT 1; END//\nDELIMITER ;\nSELECT 2;",
            "mysql"
        )
        .len(),
        2
    );
}
#[test]
fn real_dom_and_bounded_regex() {
    let good =
        syntax::html("<label for='a'>First</label><input id=a><img alt=''><a href='#a'>Go</a>")
            .unwrap();
    assert_eq!(good["issue_count"], 0);
    let broken = syntax::html(
        "<script>var x='<img>';</script><input id=a><div id=a></div><img><a href='#bad'></a>",
    )
    .unwrap();
    assert_eq!(broken["issue_count"], 4, "{broken}");
    let r = syntax::regex("([0-9]+)", "é12", Some("x$1")).unwrap();
    assert_eq!(r["matches"][0][1], serde_json::json!([2, 4]));
    assert_eq!(r["replacement"], "éx12");
    assert!(syntax::regex("(?<=a)b", "ab", None).is_err());
    assert!(syntax::regex("a", &"a".repeat(9000), None).is_err());
}
#[test]
fn warm_cache_corruption_nested_exceptions_and_skipped_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("app")).unwrap();
    fs::write(root.join("app/.gitignore"), "*.rs\n!keep.rs\n").unwrap();
    fs::write(root.join("app/skip.rs"), "fn skip(){}").unwrap();
    fs::write(root.join("app/keep.rs"), "fn old(){}").unwrap();
    fs::write(root.join("data.bin"), [0, 1]).unwrap();
    let scan = || index::build(root, 100).unwrap();
    let a = scan();
    let respect_gitignore =
        std::env::var_os("SLOPGATE_RESPECT_GITIGNORE").is_some_and(|v| v == "1");
    assert_eq!(
        a.files.iter().any(|f| f.path == "app/skip.rs"),
        !respect_gitignore
    );
    assert!(a.files.iter().any(|f| f.path == "app/keep.rs"));
    assert_eq!(index::tree_hash(&a), index::tree_hash(&scan()));
    fs::write(root.join("data.bin"), [0, 2]).unwrap();
    assert_ne!(index::tree_hash(&a), index::tree_hash(&scan()));
    let cache = root.join(".slopgate/index.v3");
    let manifest = cache.join("manifest.json");
    let data: serde_json::Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    let shard = cache.join(data["shards"][0].as_str().unwrap());
    let original = fs::read(&shard).unwrap();
    fs::write(&shard, "broken").unwrap();
    assert!(index::load(root).is_err());
    let rebuilt = scan();
    assert_eq!(fs::read(&shard).unwrap(), original);
    fs::write(&manifest, "broken").unwrap();
    assert!(index::load(root).is_err());
    assert_eq!(index::tree_hash(&scan()), index::tree_hash(&rebuilt));
    assert_eq!(
        index::tree_hash(&index::load(root).unwrap()),
        index::tree_hash(&rebuilt)
    );
    fs::write(root.join("app/keep.rs"), "fn new(){}").unwrap();
    assert!(
        scan()
            .files
            .iter()
            .filter_map(|f| f.parsed.as_ref())
            .any(|p| p.exports.iter().any(|s| s == "new")
                || p.symbols.iter().any(|s| s.name == "new"))
    );
}
