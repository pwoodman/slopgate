//! Strict, opt-in regression replay. Copies preserve dirty tracked and untracked text.
use crate::{
    engine::is_test_path,
    exec::{self, RunReceipt, RunSpec},
    index,
    policy::Policy,
    util::{self, sha256_hex},
    Result, SgError,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

type Files = BTreeMap<String, String>;
fn incomplete(why: &str) -> SgError {
    SgError::unverified("reproduction", why)
}

pub fn validate(argv: &[String]) -> Result<()> {
    let valid = match exec::test_runner(argv) {
        Some(exec::Runner::Unittest) => argv.iter().skip(3).all(|a| {
            !a.contains("..")
                && !a.contains(':')
                && !a.starts_with(['/', '\\'])
                && !matches!(a.as_str(), "-q" | "--quiet" | "-f" | "--failfast")
        }),
        Some(exec::Runner::Pytest) => {
            let start = if exec::binary(argv) == "pytest" { 1 } else { 3 };
            let mut args = argv.iter().skip(start);
            while let Some(a) = args.next() {
                if a == "-k" {
                    if !args.next().is_some_and(|v| crate::policy::selector(v)) {
                        return Err(incomplete("Expected a safe selector after -k"));
                    }
                    continue;
                }
                if matches!(
                    a.as_str(),
                    "-q" | "--quiet" | "-v" | "--verbose" | "-x" | "--maxfail=1" | "--tb=short"
                ) {
                    continue;
                }
                if a.starts_with(['-', '/', '\\', '@'])
                    || a.split('/')
                        .any(|p| matches!(p, "" | ".." | ".git" | ".slopgate"))
                    || a.contains([':', '\\', '\r', '\n'])
                {
                    return Err(incomplete("Use safe pytest flags and relative paths"));
                }
            }
            true
        }
        _ => crate::native::supported(argv),
    };
    if !valid {
        return Err(incomplete("Use local unittest/pytest, node --test --test-reporter=tap FILE, go test -json -count=1, cargo test --offline --locked --test NAME or java -ea NameTest.java (TAP)."));
    }
    Ok(())
}

pub fn capture(root: &Path, baseline: &Files) -> Result<()> {
    let dir = util::resolve_inside(root, ".slopgate/originals")?;
    fs::create_dir_all(&dir)?;
    let mut size = 0;
    for (path, hash) in baseline.iter().filter(|(p, _)| !is_test_path(p)) {
        let bytes = fs::read(util::resolve_inside(root, path)?)?;
        size += bytes.len();
        if size > 64 * 1024 * 1024 || sha256_hex(&bytes) != *hash {
            return Err(incomplete(
                "Baseline changed or exceeds the 64 MiB replay limit.",
            ));
        }
        let file = dir.join(hash);
        if !file.exists() {
            util::atomic_write(&file, &bytes)?;
        }
    }
    Ok(())
}

pub(crate) fn outcome(run: &RunReceipt, red: bool) -> Result<(BTreeSet<String>, BTreeSet<String>)> {
    let cases = run
        .cases
        .as_ref()
        .ok_or_else(|| incomplete("Missing structured test results"))?;
    let ids: BTreeSet<_> = cases.ids.iter().cloned().collect();
    let passed: BTreeSet<_> = cases.passed.iter().cloned().collect();
    let failures: BTreeSet<_> = cases.assertions.iter().cloned().collect();
    let ok = if red {
        run.status == "FAIL"
            && run.exit
                == Some(
                    if matches!(exec::test_runner(&run.argv), Some(exec::Runner::Cargo)) {
                        101
                    } else {
                        1
                    },
                )
            && !failures.is_empty()
            && cases.failures == cases.assertions.len()
    } else {
        run.status == "PASS"
            && run.exit == Some(0)
            && cases.failures == 0
            && failures.is_empty()
            && run.test_passed == Some(ids.len() as u32)
    };
    if !ok
        || run.truncated
        || ids.is_empty()
        || ids.len() != cases.ids.len()
        || passed.len() != cases.passed.len()
        || !failures.is_disjoint(&passed)
        || ids != passed.union(&failures).cloned().collect()
        || cases.errors != 0
        || cases.skipped != 0
        || cases.expected != 0
        || cases.unexpected != 0
    {
        return Err(incomplete("Expected matching test identities, assertion failures on original code and no skips, errors or cleanup failures."));
    }
    Ok((ids, failures))
}

struct RepairOutcome {
    ids: BTreeSet<String>,
    failed: BTreeSet<String>,
    errors: BTreeSet<String>,
}

fn repair_outcome(run: &RunReceipt) -> Result<RepairOutcome> {
    let missing = || {
        incomplete(
            "Expected a complete repair run without skipped, duplicate or uncollected cases.",
        )
    };
    let cases = run.cases.as_ref().ok_or_else(missing)?;
    let ids: BTreeSet<_> = cases.ids.iter().cloned().collect();
    let passed: BTreeSet<_> = cases.passed.iter().cloned().collect();
    let assertions: BTreeSet<_> = cases.assertions.iter().cloned().collect();
    let failed: BTreeSet<_> = ids.difference(&passed).cloned().collect();
    let errors: BTreeSet<_> = failed.difference(&assertions).cloned().collect();
    if run.truncated
        || ids.is_empty()
        || ids.len() != cases.ids.len()
        || passed.len() != cases.passed.len()
        || assertions.len() != cases.assertions.len()
        || !passed.is_subset(&ids)
        || !assertions.is_subset(&failed)
        || cases.failures < assertions.len()
        || cases.failures.checked_add(cases.errors) != Some(failed.len())
        || cases.skipped != 0
        || cases.expected != 0
        || cases.unexpected != 0
        || (if failed.is_empty() {
            run.status != "PASS" || run.exit != Some(0) || run.test_passed != Some(ids.len() as u32)
        } else {
            run.status != "FAIL"
                || run.exit
                    != Some(
                        if matches!(exec::test_runner(&run.argv), Some(exec::Runner::Cargo)) {
                            101
                        } else {
                            1
                        },
                    )
        })
    {
        return Err(missing());
    }
    Ok(RepairOutcome {
        ids,
        failed,
        errors,
    })
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stage {
    argv: Vec<String>,
    inputs: Vec<PinnedInput>,
    require_isolation: bool,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PinnedInput {
    path: String,
    hash: String,
}

pub(crate) fn evaluate_staged(
    engine: &crate::engine::Engine,
    edit: crate::patch::Edit,
    stage: &Stage,
) -> Result<Value> {
    if !engine.origin.trusted_location
        || !engine
            .policy
            .allowed_commands
            .as_ref()
            .is_some_and(|cmds| cmds.contains(&stage.argv))
        || !matches!(
            exec::test_runner(&stage.argv),
            Some(exec::Runner::Pytest | exec::Runner::Unittest)
        )
        || engine
            .policy
            .required_suites
            .iter()
            .any(|s| s != &stage.argv)
        || stage.inputs.is_empty()
    {
        return Err(incomplete(
            "Staging requires a fixed Python suite in a trusted external policy.",
        ));
    }
    if stage.require_isolation && engine.policy.runner_backend.is_none() {
        return Err(incomplete(
            "Staging requires the configured offline sandbox.",
        ));
    }
    evaluate(engine, &[edit], &stage.argv, Some(stage))
}

/// Compare a scoped candidate in fresh copies of one captured tree.
/// These receipts are diagnostic and never enter the task acceptance ledger.
pub(crate) fn evaluate_repair(
    engine: &crate::engine::Engine,
    edits: &[crate::patch::Edit],
    argv: &[String],
) -> Result<Value> {
    evaluate(engine, edits, argv, None)
}

fn evaluate(
    engine: &crate::engine::Engine,
    edits: &[crate::patch::Edit],
    argv: &[String],
    stage: Option<&Stage>,
) -> Result<Value> {
    if edits.iter().any(|edit| is_test_path(&edit.path)) {
        return Err(incomplete("Only implementation edits may be evaluated."));
    }
    validate(argv)?;
    let root = &engine.root;
    let policy = &engine.policy;
    let policy_hash = policy.hash()?;
    if Policy::load(root)?.0.hash()? != policy_hash {
        return Err(incomplete("Policy changed before evaluation."));
    }
    let cancel = crate::mcp::cancellation().or_else(|| engine.cancel.clone());
    let checkpoint = || -> Result<()> {
        if cancel
            .as_ref()
            .is_some_and(|f| f.load(std::sync::atomic::Ordering::Acquire))
        {
            return Err(SgError::unverified(
                "cancelled",
                "Evaluation cancelled before saving.",
            ));
        }
        Ok(())
    };
    checkpoint()?;
    let started = std::time::Instant::now();
    let initial = index::snapshot(root, policy.max_file_bytes)?;
    let files = index::file_map(&initial);
    if files.len() > 4096
        || initial
            .files
            .iter()
            .filter(|f| files.contains_key(&f.path))
            .map(|f| f.bytes)
            .sum::<u64>()
            > 64 * 1024 * 1024
    {
        return Err(incomplete("Project exceeds 64 MiB or 4096 files."));
    }
    if stage.is_some_and(|s| s.inputs.iter().any(|p| files.get(&p.path) != Some(&p.hash))) {
        return Err(incomplete(
            "A staged input changed or is outside the index.",
        ));
    }
    if edits
        .iter()
        .any(|edit| files.get(&edit.path) != Some(&edit.expected_hash))
    {
        return Err(incomplete(
            "Candidate targets changed or are outside the indexed project.",
        ));
    }
    let mut inputs = Vec::new();
    let mut size = 0;
    for (path, hash) in &files {
        checkpoint()?;
        let data =
            util::read_bytes_limited(&util::resolve_inside(root, path)?, policy.max_file_bytes)?;
        size += data.len();
        if size > 64 * 1024 * 1024 || inputs.len() >= 4096 || sha256_hex(&data) != *hash {
            return Err(incomplete(
                "Project changed or exceeds 64 MiB or 4096 files.",
            ));
        }
        inputs.push((path, data));
    }
    let capture_ms = started.elapsed().as_millis();
    let mut phases = Vec::new();
    let mut candidate_files = std::collections::BTreeMap::new();
    let mut trial = |changes: &[crate::patch::Edit],
                     mut capture: Option<&mut std::collections::BTreeMap<String, String>>,
                     variant: Option<(&str, &str)>|
     -> Result<RunReceipt> {
        checkpoint()?;
        let start = std::time::Instant::now();
        let copy = tempfile::tempdir_in(util::resolve_inside(root, ".slopgate")?)?;
        for (path, data) in &inputs {
            checkpoint()?;
            util::write_trial_file(&util::resolve_inside(copy.path(), path)?, data)?;
        }
        checkpoint()?;
        for edit in changes {
            crate::patch::patch_exact(
                copy.path(),
                &edit.path,
                &edit.search,
                &edit.replace,
                &edit.expected_hash,
            )?;
            if let Some(files) = capture.as_deref_mut() {
                // Use exactly what patch_exact staged, including CRLF conversion.
                let file = util::resolve_inside(copy.path(), &edit.path)?;
                files.insert(edit.path.clone(), std::fs::read_to_string(file)?);
            }
        }
        if let Some((path, text)) = variant {
            util::atomic_write(&util::resolve_inside(copy.path(), path)?, text.as_bytes())?;
        }
        let copy_ms = start.elapsed().as_millis();
        let snapshot = || index::snapshot(copy.path(), policy.max_file_bytes);
        let scan = std::time::Instant::now();
        let before = index::tree_hash(&snapshot()?);
        let before_ms = scan.elapsed().as_millis();
        checkpoint()?;
        let run = std::time::Instant::now();
        let result = exec::run_recorded(
            root,
            policy,
            &RunSpec {
                argv: argv.to_vec(),
                cwd: copy.path().to_path_buf(),
                timeout: std::time::Duration::from_millis(policy.command_timeout_ms.min(30_000)),
                network: false,
                extra_env: exec::suite_env(),
                max_output: policy.max_log_bytes,
                shell: false,
                hermetic: true,
                cancel: cancel.clone(),
            },
            true,
        )?;
        let run_ms = run.elapsed().as_millis();
        checkpoint()?;
        if stage.is_some_and(|s| s.require_isolation) && !result.network_isolated {
            return Err(incomplete(
                "Missing isolation evidence for the staged suite.",
            ));
        }
        let scan = std::time::Instant::now();
        if index::tree_hash(&snapshot()?) != before {
            return Err(incomplete(
                "The suite modified its indexed inputs during evaluation.",
            ));
        }
        let snapshot_ms = before_ms + scan.elapsed().as_millis();
        let cleanup = std::time::Instant::now();
        copy.close()?;
        phases.push(json!({"copy":copy_ms,"snapshot":snapshot_ms,"run":run_ms,
            "cleanup":cleanup.elapsed().as_millis()}));
        Ok(result)
    };
    let baseline = trial(&[], None, None)?;
    let before = repair_outcome(&baseline)?;
    if before.failed.is_empty() {
        return Err(incomplete(
            "Reproduce a failing baseline before evaluating a repair.",
        ));
    }
    let candidate = trial(edits, Some(&mut candidate_files), None)?;
    let after = repair_outcome(&candidate)?;
    if after.ids != before.ids
        || candidate.runner_hash != baseline.runner_hash
        || candidate.environment_hash != baseline.environment_hash
        || index::file_map(&index::snapshot(root, policy.max_file_bytes)?) != files
        || Policy::load(root)?.0.hash()? != policy_hash
    {
        return Err(incomplete(
            "Test identities, inputs, runner, environment or policy changed.",
        ));
    }
    let regression: BTreeSet<_> = after
        .failed
        .difference(&before.failed)
        .chain(after.errors.difference(&before.errors))
        .cloned()
        .collect();
    let safe = |id: &String| crate::engine::clip(&util::redact(id), 120).to_owned();
    let fixed: Vec<_> = before
        .failed
        .difference(&after.failed)
        .take(8)
        .map(safe)
        .collect();
    let regressed: Vec<_> = regression.iter().take(8).map(safe).collect();
    let retained = after.failed.len() < before.failed.len() && regression.is_empty();
    let mut checks = Vec::new();
    let mut reproduced = false;
    if retained {
        // Confirm apparent gains in a fresh tree before replacing the user's source.
        let repeat = trial(edits, None, None)?;
        let again = repair_outcome(&repeat)?;
        if again.ids != after.ids
            || again.failed != after.failed
            || again.errors != after.errors
            || repeat.runner_hash != candidate.runner_hash
            || repeat.environment_hash != candidate.environment_hash
        {
            return Err(incomplete(
                "Candidate outcomes changed on replay. No changes retained.",
            ));
        }
        reproduced = true;
        if after.failed.is_empty() && stage.is_none() {
            let mut probes = Vec::new();
            for edit in edits {
                let original = inputs
                    .iter()
                    .find(|(path, _)| **path == edit.path)
                    .map(|(_, data)| data)
                    .ok_or_else(|| incomplete("Missing original source."))?;
                let original =
                    std::str::from_utf8(original).map_err(|_| incomplete("Expected UTF-8."))?;
                let source = &candidate_files[&edit.path];
                for (position, probe) in crate::mutation::contract_probes(
                    &edit.path,
                    original,
                    source,
                    policy.mutation_budget,
                )
                .into_iter()
                .enumerate()
                {
                    probes.push((position, edit, probe));
                }
            }
            // Give each file a turn before spending the budget on a second
            // expression in the first file.
            probes.sort_by_key(|(position, _, _)| *position);
            let total = probes.len();
            for (i, (_, edit, probe)) in probes.into_iter().enumerate() {
                crate::mcp::progress(&format!("Mutation probe {}/{total}", i + 1));
                let run = trial(edits, None, Some((&edit.path, &probe.source)))?;
                let mut outcome = "inconclusive";
                let mut reason = if run.cancelled {
                    "cancelled"
                } else if run.timed_out {
                    "timeout"
                } else {
                    "incomplete_evidence"
                };
                let mut witnesses = vec![];
                if let Ok(mutant) = repair_outcome(&run) {
                    if mutant.ids == after.ids
                        && run.runner_hash == candidate.runner_hash
                        && run.environment_hash == candidate.environment_hash
                    {
                        if !mutant.errors.is_empty() {
                            reason = "test_error";
                            witnesses = mutant.errors.iter().take(3).map(safe).collect();
                        } else if mutant.failed.is_empty() {
                            outcome = "survived";
                            reason = "all_passed";
                        } else {
                            outcome = "detected";
                            reason = "assertion_failure";
                            witnesses = mutant.failed.iter().take(3).map(safe).collect();
                        }
                    } else {
                        reason = "evidence_changed";
                    }
                }
                checks.push(json!({"kind":probe.name,"path":edit.path,"line":probe.line,
                        "outcome":outcome,"reason":reason,"tests":witnesses,"advice":probe.advice,"log_id":run.id}));
                if run.timed_out || run.cancelled {
                    break;
                }
            }
        }
        if index::file_map(&index::snapshot(root, policy.max_file_bytes)?) != files
            || Policy::load(root)?.0.hash()? != policy_hash
            || crate::mcp::cancellation()
                .or_else(|| engine.cancel.clone())
                .as_ref()
                .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
        {
            return Err(incomplete(
                "Inputs or policy changed, or evaluation was cancelled.",
            ));
        }
    }
    let next = if !regressed.is_empty() {
        "Keep the previous source. Fix the regressed case before resubmitting."
    } else if !retained {
        "No additional cases passed. Recheck the caller and related definitions."
    } else if !after.failed.is_empty() {
        "Keep this partial improvement. Target the first remaining failure and rerun the same tests."
    } else if checks.iter().any(|r| r["outcome"] != "detected") {
        "Review contract gaps and add an assertion if required. Run final verification."
    } else {
        "Run final verification on the retained source."
    };
    if stage.is_some() {
        return Ok(json!({"improved":retained, "reproduced":reproduced,
            "timing_ms":{"capture":capture_ms,"trials":phases,"total":started.elapsed().as_millis()},
            "candidate_failures":after.failed.len(), "fixed":fixed, "regressed":regressed,
            "remaining":after.failed.iter().take(3).map(safe).collect::<Vec<_>>(),
            "failure":crate::engine::clip(&util::redact(&candidate.stderr_preview), 1200),
            "baseline_log_id":baseline.id, "candidate_log_id":candidate.id, "gate_evidence":false}));
    }
    Ok(
        json!({"retained":retained,"reproduced":reproduced,"contract_checks":checks,"next":next,
        "remaining":if retained {&after.failed} else {&before.failed}.iter().take(3).map(safe).collect::<Vec<_>>(),
        "baseline_failures": before.failed.len(), "candidate_failures": after.failed.len(),
        "fixed": fixed, "regressed": regressed,
        "baseline_log_id":baseline.id,"candidate_log_id":candidate.id,"gate_evidence":false}),
    )
}

pub fn prove(
    root: &Path,
    policy: &Policy,
    baseline: &Files,
    current: &Files,
    spec: &RunSpec,
    green: &RunReceipt,
) -> Result<Vec<String>> {
    validate(&spec.argv)?;
    let (green_ids, _) = outcome(green, false)?;
    let edits: Vec<_> = current
        .iter()
        .filter(|(p, h)| is_test_path(p) && baseline.get(*p) != Some(*h))
        .collect();
    if edits.is_empty()
        || !current
            .iter()
            .any(|(p, h)| !is_test_path(p) && baseline.get(p) != Some(h))
    {
        return Err(incomplete(
            "Require both an edited regression test and a production change.",
        ));
    }
    let mut expected = None;
    let mut proof = vec![];
    for _ in 0..2 {
        let parent = util::resolve_inside(root, ".slopgate")?;
        let copy = tempfile::tempdir_in(parent)?;
        for (path, hash) in baseline
            .iter()
            .filter(|(p, _)| !is_test_path(p))
            .chain(current.iter().filter(|(p, _)| is_test_path(p)))
        {
            let source = if is_test_path(path) {
                util::resolve_inside(root, path)?
            } else {
                util::resolve_inside(root, &format!(".slopgate/originals/{hash}"))?
            };
            let data = fs::read(source)?;
            if sha256_hex(&data) != *hash {
                return Err(incomplete("Replay input hash changed."));
            }
            let dst = util::resolve_inside(copy.path(), path)?;
            util::write_trial_file(&dst, &data)?;
        }
        let before = index::snapshot(copy.path(), policy.max_file_bytes)?;
        let red = exec::run_recorded(
            root,
            policy,
            &RunSpec {
                cwd: copy.path().to_path_buf(),
                ..spec.clone()
            },
            true,
        )?;
        let (ids, failures) = outcome(&red, true)?;
        if ids != green_ids
            || expected.as_ref().is_some_and(|f| f != &failures)
            || !failures.iter().all(|id| {
                edits.iter().any(|(path, _)| {
                    if crate::native::supported(&spec.argv) {
                        return if exec::binary(&spec.argv) == "go" {
                            red.cases.as_ref().and_then(|r| r.sources.get(id)) == Some(*path)
                        } else {
                            id.split_once(':')
                                .is_some_and(|(file, _)| file == path.as_str())
                        };
                    }
                    Path::new(path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| id.split(['(', '.', ')', ':']).any(|part| part == s))
                })
            })
            || red.runner_hash != green.runner_hash
            || red.environment_hash != green.environment_hash
            || index::tree_hash(&before)
                != index::tree_hash(&index::snapshot(copy.path(), policy.max_file_bytes)?)
        {
            return Err(incomplete(
                "Unstable replay, changed inputs or failure outside edited tests.",
            ));
        }
        expected = Some(failures);
        proof.push(format!("red:{}:{}", red.id, red.stderr_sha256));
        proof.push(format!("red_out:{}:{}", red.id, red.stdout_sha256));
        proof.push(format!(
            "red_cases:{}:{}",
            red.id,
            red.case_digest
                .as_deref()
                .ok_or_else(|| incomplete("Missing red result"))?
        ));
    }
    let native = crate::native::supported(&spec.argv);
    // The same authorized suite runs against one changed expression at a time.
    let mut checked = 0;
    for (path, digest) in current.iter().filter(|(p, h)| {
        !is_test_path(p)
            && baseline.get(*p) != Some(*h)
            && if native {
                matches!(
                    (exec::binary(&spec.argv), p.rsplit('.').next()),
                    ("node", Some("js" | "mjs" | "cjs" | "ts" | "mts" | "cts"))
                        | ("go", Some("go"))
                        | ("java", Some("java"))
                        | ("cargo", Some("rs"))
                )
            } else {
                p.ends_with(".py")
            }
    }) {
        if checked >= 64 {
            break;
        }
        let changed = fs::read_to_string(util::resolve_inside(root, path)?)?;
        if sha256_hex(changed.as_bytes()) != *digest {
            return Err(incomplete("Source changed before mutation review."));
        }
        let original = if let Some(hash) = baseline.get(path) {
            fs::read_to_string(util::resolve_inside(
                root,
                &format!(".slopgate/originals/{hash}"),
            )?)?
        } else {
            String::new()
        };
        let mut probes = if native {
            vec![]
        } else {
            crate::mutation::probes(&original, &changed)
        };
        for p in crate::mutation::contract_probes(path, &original, &changed, policy.mutation_budget)
        {
            if !probes.iter().any(|q| q.source == p.source) {
                probes.push(p);
            }
        }
        for variant in probes
            .into_iter()
            .take(policy.mutation_budget.min(64 - checked))
        {
            crate::mcp::progress(&format!("Mutation probe {}", checked + 1));
            let copy = tempfile::tempdir_in(util::resolve_inside(root, ".slopgate")?)?;
            let mut size = 0;
            for (name, hash) in current {
                let data = fs::read(util::resolve_inside(root, name)?)?;
                size += data.len();
                if size > 64 * 1024 * 1024 || sha256_hex(&data) != *hash {
                    return Err(incomplete("Mutation inputs changed or exceed 64 MiB."));
                }
                let dst = util::resolve_inside(copy.path(), name)?;
                util::write_trial_file(
                    &dst,
                    if name == path {
                        variant.source.as_bytes()
                    } else {
                        &data
                    },
                )?;
            }
            let before = index::tree_hash(&index::snapshot(copy.path(), policy.max_file_bytes)?);
            let run = exec::run_recorded(
                root,
                policy,
                &RunSpec {
                    cwd: copy.path().into(),
                    ..spec.clone()
                },
                true,
            )?;
            let note = format!("{}:{} {}", path, variant.line, variant.name);
            if run.status == "PASS" {
                return Err(incomplete(&format!(
                    "{note} survived. {} Log {}",
                    variant.advice, run.id
                )));
            }
            let (ids, _) = outcome(&run, true).map_err(|_| {
                incomplete(&format!(
                    "{note} lacked a clean assertion failure. Check errors and cleanup in log {}",
                    run.id
                ))
            })?;
            if ids != green_ids
                || run.runner_hash != green.runner_hash
                || run.environment_hash != green.environment_hash
                || before != index::tree_hash(&index::snapshot(copy.path(), policy.max_file_bytes)?)
            {
                return Err(incomplete(
                    "Mutation run changed the test selection or inputs.",
                ));
            }
            proof.push(format!(
                "mutation:{}:{}:{}",
                variant.name,
                variant.line,
                sha256_hex(variant.source.as_bytes())
            ));
            proof.push(format!("mutant_err:{}:{}", run.id, run.stderr_sha256));
            proof.push(format!("mutant_out:{}:{}", run.id, run.stdout_sha256));
            proof.push(format!(
                "mutant_cases:{}:{}",
                run.id,
                run.case_digest
                    .ok_or_else(|| incomplete("Missing mutation report"))?
            ));
            checked += 1;
        }
    }
    Ok(proof)
}
