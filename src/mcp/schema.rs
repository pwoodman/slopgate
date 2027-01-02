use super::*;
use crate::Result;
// Compact presentation only. Preserve every property, type, constraint and
// required field, including the staged editing contract used by OpenCode.
pub(super) fn compact_patch(tool: &mut Value) {
    fn remove_prose(v: &mut Value) {
        if let Some(obj) = v.as_object_mut() {
            obj.remove("description");
            for field in obj.values_mut() {
                remove_prose(field);
            }
        } else if let Some(items) = v.as_array_mut() {
            for item in items {
                remove_prose(item);
            }
        }
    }
    let schema = &mut tool["inputSchema"];
    remove_prose(schema);
    tool["description"] = json!("Use inspect expected_hash (create: absent). Choose unique search + replace, symbol + replace, append, hunks or operation. Batch via also with original hashes. Python scoped uses full inspect body_ranges and relative indentation. Stage requires a trusted test command. For acceptance include run, verify and finish.");
}

pub fn minimal() -> bool {
    std::env::var_os("SLOPGATE_PROFILE").is_some_and(|v| v == "minimal")
}
pub fn readonly(n: &str) -> bool {
    matches!(
        n,
        "inspect"
            | "repo_map"
            | "impact"
            | "read_log"
            | "trace"
            | "consult_playbook"
            | "probe"
            | "find_docs"
            | "curl_verify"
            | "capability_map"
            | "check_redundancy"
            | "audit_scope"
            | "verify_artifact"
    )
}
pub fn tailor(engine: &Engine, page: &mut Value) {
    let stacks: Vec<_> = [
        ("Cargo.toml", "Rust"),
        ("go.mod", "Go"),
        ("pom.xml", "Java"),
        ("build.gradle", "Java"),
        ("package.json", "JS/TS"),
        ("pyproject.toml", "Python"),
        ("requirements.txt", "Python"),
        ("project.godot", "Godot"),
        ("ProjectSettings", "Unity"),
    ]
    .into_iter()
    .filter_map(|(path, lang)| engine.root.join(path).exists().then_some(lang))
    .collect();
    if let Some(tools) = page["tools"].as_array_mut() {
        if !stacks.is_empty() {
            tools.retain(|t| {
                t["name"] != "impact"
                    || stacks
                        .iter()
                        .any(|s| matches!(*s, "JS/TS" | "Java" | "Go" | "Rust" | "Python"))
            });
        }
        for t in tools {
            if t["name"] == "probe" {
                t["description"]=json!(format!("Detected {}. kind=change_review ranks task changes and shows existing evidence. Optional target=path. Use kind=auto with a file. kind=symbol with target and qualified symbol returns declaration and callers. kind=health scores functions. See supported_probes on inspect. kind=specialist target=list for more.",if stacks.is_empty(){"mixed sources".into()}else{stacks.join(", ")}));
            }
        }
    }
}
pub fn describe(mut t: Value) -> Value {
    let name = t["name"].as_str().unwrap_or_default().to_owned();
    let n = name.as_str();
    let ro = readonly(n) || n == "plan_repair";
    t["annotations"] = json!({"readOnlyHint":ro,"destructiveHint":!ro&&!matches!(n,"trace"|"diagnose"|"export_knowledge"|"finish_task"),"idempotentHint":ro,"openWorldHint":matches!(n,"probe"|"find_docs"|"curl_verify"|"run_smart"|"patch_exact"|"regenerate_artifacts"|"check_acceptance"|"verify_slop"|"challenge_tests"|"capture_behavior"|"verify_behavior"|"check_test_stability"|"challenge_capability"|"find_coverage_gaps"|"check_performance"|"check_callers")});
    let output = match n {
        "inspect" => {
            json!({"path":{"type":"string"},"expected_hash":{"type":"string"},"text":{"type":"string"}})
        }
        "repo_map" | "read_log" => json!({"lines":{"type":"array"}}),
        "run_smart" => json!({"id":{"type":"string"},"exit":{"type":["integer","null"]}}),
        "patch_exact" => json!({"path":{"type":"string"},"after_hash":{"type":["string","null"]}}),
        "verify_slop" | "check_callers" => json!({"findings":{"type":"array"}}),
        _ => json!({"status":{"type":"string"}}),
    };
    t["outputSchema"] = json!({"type":"object","properties":output});
    let s = &mut t["inputSchema"];
    s["additionalProperties"] = json!(false);
    let props = &mut s["properties"];
    for (k, min, max) in [
        ("depth", 1, 20),
        ("expect_status", 100, 599),
        ("timeout_ms", 1, 3600000),
        ("count", 1, 200),
        ("byte_len", 1, 8192),
        ("max_lines", 1, 500),
        ("limit", 1, 20),
        ("start", 1, u32::MAX),
        ("end", 1, u32::MAX),
    ] {
        if let Some(v) = props.get_mut(k) {
            v["minimum"] = json!(min);
            v["maximum"] = json!(max);
        }
    }
    if let Some(p) = props.get_mut("path") {
        p["minLength"] = json!(1);
        p["maxLength"] = json!(4096)
    }
    if let Some(p) = props.get_mut("expected_hash") {
        p["minLength"] = json!(1);
        p["maxLength"] = json!(128)
    }
    if n == "challenge_tests" {
        props["example"]["minimum"] = json!(i64::MIN);
        props["example"]["maximum"] = json!(i64::MAX);
    }
    if n == "patch_exact" && !repair_profile() {
        crate::patch::extend_schema(s);
    }
    t
}
pub fn check(s: &Value, v: &Value, path: &str) -> Result<()> {
    let err = |why: &str| SgError::fail("args", format!("{path}: {why}"));
    if s["enum"].as_array().is_some_and(|a| !a.contains(v)) {
        return Err(err("value outside enum"));
    }
    match s["type"].as_str() {
        Some("object") => {
            let o = v.as_object().ok_or_else(|| err("expected object"))?;
            for k in s["required"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if !o.contains_key(k) {
                    return Err(SgError::fail(
                        "args",
                        format!("{path}/{k}: missing required field"),
                    ));
                }
            }
            for (k, item) in o {
                let child = format!("{path}/{}", k.replace('~', "~0").replace('/', "~1"));
                let prop = s["properties"]
                    .get(k)
                    .ok_or_else(|| SgError::fail("args", format!("{child}: unknown field")))?;
                check(prop, item, &child)?;
            }
        }
        Some("array") => {
            let a = v.as_array().ok_or_else(|| err("expected array"))?;
            if !(s["minItems"].as_u64().unwrap_or(0)..=s["maxItems"].as_u64().unwrap_or(256))
                .contains(&(a.len() as u64))
            {
                return Err(err("array size outside bounds"));
            }
            for (i, item) in a.iter().enumerate() {
                check(&s["items"], item, &format!("{path}/{i}"))?
            }
        }
        Some("integer") => {
            let n = v.as_i64().ok_or_else(|| err("expected integer"))?;
            if !(s["minimum"].as_i64().unwrap_or(0)
                ..=s["maximum"].as_i64().unwrap_or(u32::MAX as i64))
                .contains(&n)
            {
                return Err(err("integer outside bounds"));
            }
        }
        Some("string") => {
            let text = v.as_str().ok_or_else(|| err("expected string"))?;
            if text.contains('\0')
                || !(s["minLength"].as_u64().unwrap_or(0)
                    ..=s["maxLength"].as_u64().unwrap_or(2_500_000))
                    .contains(&(text.chars().count() as u64))
            {
                return Err(err("invalid string length or NUL"));
            }
        }
        Some("boolean") if v.is_boolean() => {}
        _ => return Err(err("invalid type")),
    }
    if let Some(alts) = s["oneOf"].as_array() {
        if alts
            .iter()
            .filter(|a| {
                a["required"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .all(|k| v.get(k).is_some())
            })
            .count()
            != 1
        {
            return Err(err("choose exactly one edit mode"));
        }
    }
    Ok(())
}
