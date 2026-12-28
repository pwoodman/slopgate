//! Operator-defined behavioral contracts and advisory, disposable test trials.
use super::*;
use crate::replay;
mod knowledge;
pub(crate) const TOOLS:&[(&str,&str)]=&[
 ("capture_behavior","Before editing, freeze all operator-defined observations after repeated stable controls and per-feature knockouts."),
 ("challenge_capability","Disable one named function in disposable copies. Choose a configured capability or path, function and approved Python unittest or Node TAP argv."),
 ("capability_map","Map configured features and inferred functions to modules, dependencies and tests. Optional path, capability and one-based start."),
 ("verify_behavior","Compare current observations to the frozen contract. Omit capability to run the complete final check."),
 ("check_test_stability","Repeat a capability or public test argv three times and compare case identities and outcomes."),
 ("find_coverage_gaps","Retest configured features against knockouts. Unconfigured candidates have no demonstrated coverage."),
 ("plan_repair","Prioritize changed and failing features. Targeted checks must be followed by complete verification."),
 ("check_redundancy","Find repeated function bodies and simple forwarding wrappers. Advisory only, verify any simplification."),
 ("audit_scope","Check scope for missing targets, missing dependencies and affected consumers. Optional path or capability."),
 ("check_performance","Compare repeated trial timings and reported peak bytes against frozen metrics and operator budgets."),
 ("export_knowledge","Save a bounded, scoped capability map under .slopgate. No test contents or execution rights."),
 ("verify_artifact","Verify operator-pinned files, or compare one project path with an expected SHA-256. JSON is also parsed."),
];
pub(crate) fn is_tool(name: &str) -> bool {
    TOOLS.iter().any(|x| x.0 == name)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capability {
    pub name: String,
    pub path: String,
    pub function: String,
    #[serde(default)]
    pub requires: Vec<String>,
    pub verifier: PathBuf,
    pub sha256: String,
    pub argv: Vec<String>,
    pub cases: Vec<String>,
    #[serde(default)]
    pub approved_observation: Option<String>,
    #[serde(default)]
    pub max_ms: Option<u64>,
    #[serde(default)]
    pub max_slowdown_percent: Option<u32>,
    #[serde(default)]
    pub max_peak_bytes: Option<u64>,
    #[serde(default)]
    pub artifacts: BTreeMap<String, String>,
}
fn gap(reason: &str) -> SgError {
    SgError::unverified("behavior", reason)
}
fn args(reason: &str) -> SgError {
    SgError::fail("args", reason)
}
fn digest(v: &str) -> bool {
    v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit())
}
fn relative(p: &str) -> bool {
    !p.contains(['\\', ':', '\0'])
        && p.split('/').all(|s| {
            !matches!(
                s.to_ascii_lowercase().as_str(),
                "" | "." | ".." | ".slopgate" | ".git"
            )
        })
}
fn private_name(argv: &[String]) -> Option<&'static str> {
    let v: Vec<_> = argv.iter().map(String::as_str).collect();
    match v.as_slice() {
        ["python" | "python3", "-m", "unittest", "test_behavior"] => Some("test_behavior.py"),
        ["node", "--test", "--test-reporter=tap", "behavior.test.js"] => Some("behavior.test.js"),
        _ => None,
    }
}
pub(crate) fn validate_policy(caps: &[Capability]) -> Result<()> {
    let names: BTreeSet<_> = caps.iter().map(|c| &c.name).collect();
    if caps.len() > 16
        || names.len() != caps.len()
        || caps.iter().any(|c| {
            c.name.trim().is_empty()
                || c.name.len() > 80
                || c.function.trim().is_empty()
                || !relative(&c.path)
                || is_test_path(&c.path)
                || !c.verifier.is_absolute()
                || !digest(&c.sha256)
                || c.cases.is_empty()
                || c.cases.iter().any(|s| s.trim().is_empty())
                || private_name(&c.argv).is_none()
                || c.approved_observation.as_ref().is_some_and(|s| !digest(s))
                || c.artifacts.len() > 16
                || c.artifacts.iter().any(|(p, h)| !relative(p) || !digest(h))
                || c.requires
                    .iter()
                    .any(|n| n == &c.name || !names.contains(n))
        })
    {
        return Err(args("Use at most 16 uniquely named capabilities with source, dependencies, pinned external verifier, supported argv and required case IDs."));
    }
    Ok(())
}

type Files = BTreeMap<String, String>;
fn verifier(e: &Engine, c: &Capability) -> Result<Vec<u8>> {
    let file = c
        .verifier
        .canonicalize()
        .map_err(|_| gap("External verifier unavailable."))?;
    if !e.origin.trusted_location || util::path_within(&e.root, &file) {
        return Err(gap("Verifier must be outside the project."));
    }
    let data = util::read_bytes_limited(&file, 1_048_576)
        .map_err(|_| gap("Cannot read external verifier."))?;
    if !sha256_hex(&data).eq_ignore_ascii_case(&c.sha256) {
        return Err(gap("External verifier digest changed."));
    }
    Ok(data)
}
fn artifact(e: &Engine, path: &str, hash: &str) -> Result<Value> {
    if !relative(path) || !digest(hash) {
        return Err(args(
            "Provide a relative project path and a 64 digit SHA-256.",
        ));
    }
    let file = util::resolve_inside(&e.root, path)?;
    let bytes = util::read_bytes_limited(&file, e.policy.max_file_bytes)
        .map_err(|_| gap("Artifact unavailable or exceeds policy.max_file_bytes."))?;
    let valid = !path.to_ascii_lowercase().ends_with(".json")
        || serde_json::from_slice::<Value>(&bytes).is_ok();
    let actual = sha256_hex(&bytes);
    Ok(
        json!({"path":util::redact(path),"sha256":actual,"bytes":bytes.len(),"format_valid":valid,"status":if valid&&actual.eq_ignore_ascii_case(hash){"PASS"}else{"FAIL"}}),
    )
}
fn artifacts(e: &Engine, c: &Capability) -> Result<Vec<Value>> {
    c.artifacts.iter().map(|(p, h)| artifact(e, p, h)).collect()
}
fn check_pins(e: &Engine) -> Result<()> {
    for c in &e.policy.capabilities {
        verifier(e, c)?;
        if artifacts(e, c)?.iter().any(|v| v["status"] != "PASS") {
            return Err(gap("Required artifact changed."));
        }
    }
    Ok(())
}
fn state(e: &Engine, name: &str) -> Result<PathBuf> {
    util::resolve_inside(&e.root, &format!(".slopgate/{name}.json"))
}
#[derive(Serialize, Deserialize)]
struct BaselineData {
    task: String,
    entries: BTreeMap<String, Sample>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
struct Sample {
    identity: String,
    observation: String,
    ms: u64,
    peak: Option<u64>,
}
fn frozen(e: &Engine, t: &TaskFile) -> Result<BaselineData> {
    let pin = t
        .behavior_digest
        .as_ref()
        .ok_or_else(|| gap("Run capture_behavior before editing."))?;
    let bytes = util::read_bytes_limited(&state(e, "behavior")?, 262144)
        .map_err(|_| gap("Missing frozen behavior."))?;
    if &sha256_hex(&bytes) != pin {
        return Err(gap("Frozen contract changed."));
    }
    let data: BaselineData = serde_json::from_slice(&bytes)?;
    if data.task != t.id || data.entries.len() != e.policy.capabilities.len() {
        return Err(gap("Contract belongs to another task."));
    }
    Ok(data)
}
pub(super) fn gate(e: &Engine, t: &TaskFile, tree: &str) -> Result<Option<String>> {
    if e.policy.capabilities.is_empty() || t.behavior_digest.is_none() {
        return Ok(None);
    }
    frozen(e, t)?;
    let file = state(e, "behavior-check")?;
    if !file.is_file() {
        return Ok(None);
    }
    let v: Value = util::read_json(&file)?;
    if v["status"] != "PASS" || v["tree"] != tree || v["task"] != task_fingerprint(t)? {
        return Ok(None);
    }
    let digest = sha256_hex(&serde_json::to_vec(&v)?);
    let history = evidence::for_task(&e.root, &t.id)?;
    let Some(receipt) = history.iter().rev().find(|r| r.kind == "behavior") else {
        return Ok(None);
    };
    if receipt.invalidated
        || receipt.status != Status::Pass
        || receipt.tree_hash != tree
        || receipt.policy_hash != t.policy_hash
        || !receipt.inputs.contains(&digest)
    {
        return Ok(None);
    }
    check_pins(e)?;
    Ok(Some(format!("behavior:{}", receipt.id)))
}

fn snapshot(e: &Engine) -> Result<Index> {
    index::snapshot(&e.root, e.policy.max_file_bytes)
}
fn unchanged(e: &Engine, tree: &str) -> Result<()> {
    if index::tree_hash(&snapshot(e)?) != tree
        || Policy::load(&e.root)?.0.hash()? != e.policy.hash()?
    {
        return Err(gap(
            "Project or policy changed during verification. Repeat on stable inputs.",
        ));
    }
    Ok(())
}
fn inputs(e: &Engine, files: &Files) -> Result<BTreeMap<String, Vec<u8>>> {
    if files.len() > 4096 {
        return Err(gap("Trial exceeds 4096 files."));
    }
    let mut size = 0;
    let mut out = BTreeMap::new();
    for (p, h) in files {
        let b =
            util::read_bytes_limited(&util::resolve_inside(&e.root, p)?, e.policy.max_file_bytes)?;
        size += b.len();
        if size > 64 * 1024 * 1024 || sha256_hex(&b) != *h {
            return Err(gap("Trial exceeds 64 MiB or source changed."));
        }
        out.insert(p.clone(), b);
    }
    Ok(out)
}

fn knockout(path: &str, source: &str, function: &str) -> Result<String> {
    let lang = match path.rsplit('.').next() {
        Some("py") => "python",
        Some("js" | "cjs" | "mjs") => "javascript",
        _ => return Err(gap("Choose a Python or JavaScript function.")),
    };
    let tree = crate::grammar::parse_bounded(lang, source, std::time::Instant::now())
        .filter(|t| !t.root_node().has_error())
        .ok_or_else(|| gap("Incomplete source parse."))?;
    let mut cur = tree.walk();
    let mut found = vec![];
    loop {
        let n = cur.node();
        if matches!(
            n.kind(),
            "function_definition"
                | "function_declaration"
                | "arrow_function"
                | "function_expression"
        ) {
            let name = n.child_by_field_name("name").or_else(|| {
                n.parent().and_then(|p| {
                    p.child_by_field_name("name")
                        .or_else(|| p.child_by_field_name("left"))
                })
            });
            if name.is_some_and(|id| &source[id.byte_range()] == function) {
                if let Some(body) = n.child_by_field_name("body") {
                    found.push(body);
                }
            }
        }
        if cur.goto_first_child() {
            continue;
        }
        while !cur.goto_next_sibling() {
            if !cur.goto_parent() {
                let [body] = found.as_slice() else {
                    return Err(gap("Choose a unique named function body for knockout."));
                };
                let replacement = if lang == "python" {
                    "return None"
                } else if body.kind() == "statement_block" {
                    "{ return null; }"
                } else {
                    "null"
                };
                let mut changed = source.to_owned();
                changed.replace_range(body.byte_range(), replacement);
                if changed == source {
                    return Err(gap("Knockout would leave the function unchanged."));
                }
                return Ok(changed);
            }
        }
    }
}

struct Trial<'a> {
    engine: &'a Engine,
    files: &'a BTreeMap<String, Vec<u8>>,
    argv: &'a [String],
    cap: Option<&'a Capability>,
}
impl Trial<'_> {
    fn run(&self, modified: Option<(&str, &str)>) -> Result<(Sample, BTreeSet<String>)> {
        let e = self.engine;
        let policy = &e.policy;
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        if util::path_within(&e.root, &root.canonicalize()?) {
            return Err(gap("Set the temporary directory outside the project."));
        }
        let mut spec = RunSpec {
            argv: self.argv.to_vec(),
            cwd: e.root.clone(),
            timeout: Duration::from_millis(policy.command_timeout_ms.min(30000)),
            network: false,
            extra_env: exec::suite_env(),
            max_output: policy.max_log_bytes,
            shell: false,
            hermetic: true,
            cancel: crate::mcp::cancellation().or_else(|| e.cancel.clone()),
        };
        let program = exec::preflight(&e.root, policy, &spec)?;
        for (path, b) in self.files {
            let data = modified
                .filter(|(p, _)| p == path)
                .map_or(b.as_slice(), |(_, s)| s.as_bytes());
            util::write_trial_file(&util::resolve_inside(root, path)?, data)?;
        }
        if let Some(c) = self.cap {
            let name =
                private_name(self.argv).ok_or_else(|| gap("Unsupported verifier command."))?;
            if root.join(name).exists() || root.join("behavior.json").exists() {
                return Err(gap("Reserved trial filename already exists."));
            }
            util::write_trial_file(&root.join(name), &verifier(e, c)?)?;
        }
        let before = index::file_map(&index::snapshot(root, policy.max_file_bytes)?);
        spec.cwd = root.to_owned();
        if exec::preflight(root, policy, &spec)? != program {
            return Err(gap("Trial executable changed."));
        }
        let run = exec::run_recorded(root, policy, &spec, true)
            .map_err(|_| gap("Trial execution failed. Check the test runner and policy."))?;
        let mut after = index::file_map(&index::snapshot(root, policy.max_file_bytes)?);
        if self.cap.is_some() {
            after.remove("behavior.json");
        }
        if before != after {
            return Err(gap("Test modified trial inputs."));
        }
        let (ids,failures)=replay::outcome(&run,run.status=="FAIL").map_err(|_|gap("Trial was inconclusive. Check for crashes, skips, timeouts or missing test identities."))?;
        if self
            .cap
            .is_some_and(|c| !c.cases.iter().all(|id| ids.contains(id)))
        {
            return Err(gap("Expected private case IDs were not executed."));
        }
        let identity = sha256_hex(&serde_json::to_vec(&(
            ids,
            run.runner_hash,
            run.environment_hash,
        ))?);
        let mut sample = Sample {
            identity,
            observation: String::new(),
            ms: run.duration_ms as u64,
            peak: None,
        };
        if self.cap.is_some() && failures.is_empty() {
            let data =
                util::read_bytes_limited(&util::resolve_inside(root, "behavior.json")?, 262144)
                    .map_err(|_| gap("Verifier must write behavior.json."))?;
            let v: Value =
                serde_json::from_slice(&data).map_err(|_| gap("Invalid verifier JSON."))?;
            if !v["outputs"].is_array()
                || v["outputs"].as_array().is_none_or(Vec::is_empty)
                || !v["defaults"].is_object()
                || !v["exceptions"].is_array()
            {
                return Err(gap(
                    "Expected nonempty outputs, exceptions array and defaults object.",
                ));
            }
            sample.observation = sha256_hex(&serde_json::to_vec(
                &json!({"outputs":v["outputs"],"exceptions":v["exceptions"],"defaults":v["defaults"]}),
            )?);
            sample.peak = v["peak_bytes"].as_u64();
        }
        Ok((sample, failures))
    }
    fn stable(&self) -> Result<Sample> {
        let mut trials = Vec::new();
        for i in 1..=3 {
            crate::mcp::progress(&format!("Behavior trial {i}/3"));
            let (s, failures) = self.run(None)?;
            if !failures.is_empty() {
                return Err(SgError::fail(
                    "behavior_regression",
                    "Control assertion failed. Review this capability.",
                ));
            }
            if trials.first().is_some_and(|old: &Sample| {
                s.identity != old.identity
                    || s.observation != old.observation
                    || s.peak.is_some() != old.peak.is_some()
            }) {
                return Err(gap("Unstable observations, runner or test identities."));
            }
            trials.push(s);
        }
        trials.sort_by_key(|s| s.ms);
        let peak = trials.iter().filter_map(|s| s.peak).max();
        let mut s = trials.swap_remove(1);
        s.peak = peak;
        Ok(s)
    }
    fn challenge(&self, path: &str, function: &str, control: &Sample) -> Result<bool> {
        let src = self
            .files
            .get(path)
            .and_then(|v| std::str::from_utf8(v).ok())
            .filter(|_| !is_test_path(path))
            .ok_or_else(|| gap("Choose an indexed source file."))?;
        let changed = knockout(path, src, function)?;
        let (a, red) = self.run(Some((path, &changed)))?;
        let (b, again) = self.run(Some((path, &changed)))?;
        if a.identity != control.identity || b.identity != control.identity || red != again {
            return Err(gap("Unstable knockout or changed test selection."));
        }
        Ok(!red.is_empty()
            && self
                .cap
                .is_none_or(|c| c.cases.iter().any(|id| red.contains(id))))
    }
}

fn performance(c: &Capability, start: &Sample, end: &Sample) -> Value {
    let within = end.ms <= c.max_ms.unwrap_or(u64::MAX)
        && c.max_slowdown_percent
            .is_none_or(|pct| end.ms as u128 * 100 <= start.ms as u128 * (100 + pct as u128))
        && c.max_peak_bytes
            .is_none_or(|limit| end.peak.is_some_and(|p| p <= limit));
    json!({"within_budget":within,"baseline_ms":start.ms,"median_ms":end.ms,"baseline_peak_bytes":start.peak,"peak_bytes":end.peak})
}
pub(crate) fn call(e: &Engine, tool: &str, a: &Value) -> Result<Value> {
    let _lock = if matches!(
        tool,
        "capability_map" | "audit_scope" | "check_redundancy" | "verify_artifact"
    ) {
        None
    } else {
        Some(util::RepoLock::acquire(&e.root)?)
    };
    let policy = e.policy.hash()?;
    if policy != Policy::load(&e.root)?.0.hash()? {
        return Err(gap("Reopen the changed policy."));
    }
    let name = a["capability"].as_str();
    let caps: Vec<_> = e
        .policy
        .capabilities
        .iter()
        .filter(|c| name.is_none_or(|n| c.name == n))
        .collect();
    if name.is_some() && caps.is_empty() {
        return Err(args("Unknown capability. Use capability_map."));
    }
    if matches!(
        tool,
        "capability_map" | "plan_repair" | "check_redundancy" | "audit_scope" | "export_knowledge"
    ) || tool == "find_coverage_gaps" && caps.is_empty()
    {
        return knowledge::query(e, tool, a);
    }
    if tool == "verify_artifact" {
        if let Some(path) = a["path"].as_str() {
            if name.is_some() {
                return Err(args("Choose a capability or a path and digest."));
            }
            return artifact(e, path, a["sha256"].as_str().unwrap_or(""));
        }
        if !a["sha256"].is_null() {
            return Err(args("Supply the artifact path."));
        }
        let mut items = vec![];
        for c in &caps {
            items.extend(artifacts(e, c)?)
        }
        if items.is_empty() {
            return Err(gap(
                "No operator artifacts configured. Supply path and sha256.",
            ));
        }
        return Ok(
            json!({"status":if items.iter().all(|v|v["status"]=="PASS"){"PASS"}else{"FAIL"},"items":items}),
        );
    }
    let index = snapshot(e)?;
    let files = index::file_map(&index);
    let tree = index::tree_hash(&index);
    if !a["argv"].is_null() {
        if name.is_some() {
            return Err(args("Public trials cannot override a private capability."));
        }
        let argv: Vec<String> = serde_json::from_value(a["argv"].clone())?;
        replay::validate(&argv)?;
        if !matches!(
            exec::test_runner(&argv),
            Some(exec::Runner::Unittest | exec::Runner::Node)
        ) {
            return Err(args("Use approved Python unittest or Node TAP argv."));
        }
        let data = inputs(e, &files)?;
        let trial = Trial {
            engine: e,
            files: &data,
            argv: &argv,
            cap: None,
        };
        let control = trial.stable()?;
        let status = if tool == "challenge_capability" {
            if trial.challenge(
                a["path"].as_str().ok_or_else(|| args("Supply path."))?,
                a["function"]
                    .as_str()
                    .ok_or_else(|| args("Supply function."))?,
                &control,
            )? {
                "DETECTED"
            } else {
                "WEAK"
            }
        } else {
            "STABLE"
        };
        unchanged(e, &tree)?;
        let mut report =
            json!({"status":status,"controls":3,"median_ms":control.ms,"gate_evidence":false});
        if tool == "challenge_capability" {
            report["observed"] = json!({
                "path":a["path"],"function":a["function"],"knockout_runs":2,
                "tests_failed_with_knockout":status=="DETECTED"
            });
            report["conclusion"] = json!(if status == "DETECTED" {
                "The same tests failed twice only after disabling the function. The suite caught this change."
            } else {
                "The suite still passed twice with the function disabled. Add an assertion that depends on its behavior."
            });
        }
        return Ok(report);
    }
    if !a["path"].is_null() || !a["function"].is_null() {
        return Err(args("Public trials need path, function and argv."));
    }
    if caps.is_empty() {
        return Err(gap(
            "Configure capabilities through an external SLOPGATE_POLICY.",
        ));
    }
    let mut task = load_task(&e.root)?;
    if task.policy_hash != policy {
        return Err(gap("Task policy changed."));
    }
    let capture = tool == "capture_behavior";
    let compare = matches!(tool, "verify_behavior" | "check_performance");
    if capture && (task.behavior_digest.is_some() || files != task.protected) {
        return Err(gap("Capture once on the original task tree, before edits."));
    }
    let baseline = if compare {
        Some(frozen(e, &task)?)
    } else {
        None
    };
    let mut entries = BTreeMap::new();
    let mut items = vec![];
    let complete = tool == "verify_behavior" && name.is_none();
    let report = state(e, "behavior-check")?;
    let task_key = task_fingerprint(&task)?;
    let previous = if report.is_file() {
        Some(util::read_json::<Value>(&report)?)
    } else {
        None
    };
    let attempt = previous
        .as_ref()
        .filter(|v| {
            v["task"] == task_key
                && v["tree"] == tree
                && v["status"] != "PASS"
                && v["status"] != "PARTIAL"
                && v["selection"] == a["capability"]
                && v["tool"] == tool
        })
        .and_then(|v| v["attempt"].as_u64())
        .unwrap_or(0)
        .saturating_add(1);
    if compare {
        util::write_json(
            &report,
            &json!({"status":"UNVERIFIED","task":task_key,"attempt":attempt,"tree":tree}),
        )?
    }
    let data = inputs(e, &files)?;
    for c in caps {
        let trial = Trial {
            engine: e,
            files: &data,
            argv: &c.argv,
            cap: Some(c),
        };
        let evaluate = || -> Result<(Sample, Value)> {
            let s = trial.stable()?;
            let mut row = json!({"capability":c.name,"status":"PASS","controls":3,"observation_sha256":s.observation});
            if matches!(
                tool,
                "capture_behavior"
                    | "challenge_capability"
                    | "find_coverage_gaps"
                    | "verify_behavior"
            ) {
                let detected = trial.challenge(&c.path, &c.function, &s)?;
                row["knockout"] = json!(if detected { "DETECTED" } else { "SURVIVED" });
                if !detected {
                    row["status"] = json!("WEAK")
                }
            }
            if c.max_peak_bytes.is_some() && s.peak.is_none() {
                return Err(gap(
                    "Verifier must report peak_bytes for the memory budget.",
                ));
            }
            if let Some(b) = &baseline {
                let old = b
                    .entries
                    .get(&c.name)
                    .ok_or_else(|| gap("Capability missing from baseline."))?;
                let expected = c.approved_observation.as_ref().unwrap_or(&old.observation);
                let perf = performance(c, old, &s);
                let same =
                    expected.eq_ignore_ascii_case(&s.observation) && s.identity == old.identity;
                row["matches_contract"] = json!(same);
                if !same || perf["within_budget"] != true {
                    row["status"] = json!("FAIL")
                }
                row["performance"] = perf;
                if tool == "verify_behavior"
                    && artifacts(e, c)?.iter().any(|r| r["status"] != "PASS")
                {
                    row["status"] = json!("FAIL");
                    row["artifact_mismatch"] = json!(true);
                }
            }
            Ok((s, row))
        };
        match evaluate() {
            Ok((sample, row)) => {
                items.push(row);
                entries.insert(c.name.clone(), sample);
            }
            Err(err) => {
                let status = if err.code == "behavior_regression" {
                    "FAIL"
                } else {
                    "UNVERIFIED"
                };
                let reason = if matches!(err.code, "behavior" | "behavior_regression") {
                    err.message.as_str()
                } else {
                    "Check policy, supported inputs and runner availability."
                };
                items.push(json!({"capability":c.name,"status":status,"reason":reason}));
            }
        }
    }
    unchanged(e, &tree)?;
    let ok = items.iter().all(|r| r["status"] == "PASS");
    let status = if ok {
        "PASS"
    } else if items.iter().any(|r| r["status"] == "FAIL") {
        "FAIL"
    } else if items.iter().any(|r| r["status"] == "UNVERIFIED") {
        "UNVERIFIED"
    } else {
        "WEAK"
    };
    if ok && capture {
        let bytes = serde_json::to_vec(&BaselineData {
            task: task.id.clone(),
            entries,
        })?;
        util::atomic_write(&state(e, "behavior")?, &bytes)?;
        task.behavior_digest = Some(sha256_hex(&bytes));
        util::write_json(&state(e, "task")?, &task)?;
    }
    if compare {
        let state = if complete || !ok { status } else { "PARTIAL" };
        let body = json!({"status":state,"task":task_key,"tree":tree,"items":items,"attempt":attempt,"selection":name,"tool":tool,"at":util::rfc3339_now()});
        let digest = sha256_hex(&serde_json::to_vec(&body)?);
        let receipt = evidence::bind(
            &task.id,
            "behavior",
            Status::parse(state),
            &tree,
            &policy,
            &[tool.into()],
            "slopgate",
            false,
            &[digest],
            None,
            0,
            None,
        );
        evidence::store(&e.root, &receipt)?;
        util::write_json(&report, &body)?;
    }
    let next = if !ok {
        "Inspect plan_repair and correct the cause."
    } else if capture {
        "Contract frozen. Edit the implementation."
    } else if complete {
        "Run all required suites and verify_slop."
    } else {
        "Only a full verify_behavior can satisfy the behavior gate."
    };
    let mut response =
        json!({"status":status,"items":items,"full_verification":complete,"next":next});
    if tool == "find_coverage_gaps" && name.is_none() {
        let inferred = knowledge::query(e, tool, a)?;
        response["unmapped"] = inferred["items"].clone();
        response["unmapped_total"] = inferred["total"].clone();
        if ok && (inferred["total"] != 0 || inferred["limited"] == true) {
            response["status"] = json!("UNVERIFIED");
            response["next"] = json!(
                "Review unmapped candidates. Import links alone cannot demonstrate coverage."
            );
        }
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn knockout_preserves_signature_and_neighbors() {
        let py = "def save(x=42):\n    return x+1\n\ndef saved(): return 5\n";
        assert_eq!(
            knockout("api.py", py, "save").unwrap(),
            py.replace("return x+1", "return None")
        );
        let js = "const save = (x=2) => x+1; const other=4;";
        assert_eq!(
            knockout("api.js", js, "save").unwrap(),
            js.replace("x+1", "null")
        );
    }
    #[test]
    fn rejects_ambiguous_or_missing_bodies() {
        let py = "def save(): pass\ndef save(x): return x";
        assert!(knockout("api.py", py, "save").is_err());
        assert!(knockout("api.py", py, "missing").is_err());
        assert!(knockout("api.py", "def save(): return None", "save").is_err());
    }
    #[test]
    fn budgets_apply_on_boundary_and_require_memory_evidence() {
        let cap:Capability=serde_json::from_value(json!({"name":"price","function":"cost","path":"p.py","argv":[],"cases":[],"verifier":"x","sha256":"","max_ms":120,"max_slowdown_percent":10,"max_peak_bytes":128})).unwrap();
        let start = Sample {
            identity: String::new(),
            observation: String::new(),
            ms: 100,
            peak: Some(128),
        };
        let mut end = start.clone();
        end.ms = 110;
        assert_eq!(performance(&cap, &start, &end)["within_budget"], true);
        end.ms = 111;
        assert_eq!(performance(&cap, &start, &end)["within_budget"], false);
        end.ms = 100;
        end.peak = None;
        assert_eq!(performance(&cap, &start, &end)["within_budget"], false);
    }
}
