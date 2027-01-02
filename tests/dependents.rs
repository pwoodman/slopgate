use serde_json::json;
use slopgate::{engine::Engine, policy::Policy, util};
use std::fs;

#[test]
fn changed_and_deleted_shared_code_require_transitive_but_not_unrelated_suites() {
    for remove in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let p = root.path();
        for d in ["shared", "billing", "store", ".slopgate"] {
            fs::create_dir(p.join(d)).unwrap();
        }
        fs::write(p.join("shared/rate.ts"), "export const rate = 1;\n").unwrap();
        fs::write(
            p.join("billing/fee.ts"),
            "import {rate} from '../shared/rate';\nexport const fee = rate;\n",
        )
        .unwrap();
        fs::write(
            p.join("store/cost.ts"),
            "import {fee} from '../billing/fee';\nexport const cost = fee;\n",
        )
        .unwrap();
        let mut policy = Policy::default();
        for dir in ["store", "billing", "unused"] {
            policy.component_suites.insert(
                dir.into(),
                vec![vec![
                    "node".into(),
                    "--test".into(),
                    format!("{dir}.test.js"),
                ]],
            );
        }
        util::write_json(&p.join(".slopgate/policy.json"), &policy).unwrap();
        let engine = Engine::open(p.into()).unwrap();
        engine
            .begin(
                "change",
                vec!["update rate".into()],
                vec!["works".into()],
                vec![],
                "baseline",
                None,
            )
            .unwrap();
        if remove {
            fs::remove_file(p.join("shared/rate.ts")).unwrap();
        } else {
            fs::write(p.join("shared/rate.ts"), "export const rate = 2;\n").unwrap();
        }
        let review = engine.probe("change_review", "").unwrap();
        let links = &review["review_first"][0]["links"];
        assert_eq!(
            links["snapshot"],
            if remove { "baseline" } else { "current" }
        );
        assert_eq!(links["importers"], json!(["billing/fee.ts"]));
        assert_eq!(review["evidence"]["missing_or_invalid_suites"], 2);
        let report = engine.verify(None).unwrap();
        assert_eq!(
            report["missing_suites"],
            json!([
                ["node", "--test", "billing.test.js"],
                ["node", "--test", "store.test.js"]
            ]),
            "{report}"
        );
        assert!(engine.finish().is_err());
    }
}

#[test]
fn warm_navigation_matches_fresh_after_bursts_same_size_rename_and_delete() {
    let root = tempfile::tempdir().unwrap();
    let p = root.path();
    for n in 0..260 {
        fs::write(p.join(format!("a{n}.ts")), "export const a = 1;\n").unwrap();
    }
    let file = p.join("s.ts");
    fs::write(&file, "import {a} from './a1';\n").unwrap();
    let engine = Engine::open(p.into()).unwrap();
    let query = |e: &Engine| e.impact(&["a1.ts".into()], "reverse", 3, None).unwrap();
    let first = query(&engine);
    assert_eq!(query(&engine), first);
    assert_eq!(query(&engine), first);
    let time = file.metadata().unwrap().modified().unwrap();
    for _ in 0..12 {
        fs::write(&file, "import {a} from './a2';\n").unwrap();
    }
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(time)
        .unwrap();
    let current = query(&engine);
    assert_ne!(first, current);
    assert_eq!(query(&Engine::open(p.into()).unwrap()), current);
    fs::write(&file, "import {a} from './a1';\n").unwrap();
    fs::rename(&file, p.join("renamed.ts")).unwrap();
    assert_eq!(query(&engine), query(&Engine::open(p.into()).unwrap()));
    fs::remove_file(p.join("renamed.ts")).unwrap();
    assert_eq!(query(&engine), query(&Engine::open(p.into()).unwrap()));
}
