//! Advisory review of the active task. Never run a command or issue a receipt here.
use super::*;
use crate::assist::quality::{self, Operation, TestQuality};
use std::cmp::Reverse;

const ROWS: usize = 8;
const EXAMPLES: usize = 3;
const TEST_BYTES: u64 = 4 * 1024 * 1024;
const OPERATION_BYTES: u64 = 4 * 1024 * 1024;

// A general suite has no declared requirement mapping. Only use external policy labels.
fn requirement_evidence(requirements: &[String], policy: &Policy, suites: &SuiteChecks) -> Value {
    let mut rows = Vec::new();
    let mut covered = 0;
    for (index, requirement) in requirements.iter().enumerate() {
        let mut required = 0;
        let mut receipts = Vec::new();
        for test in &policy.acceptance_tests {
            if !test.requirements.contains(requirement) {
                continue;
            }
            required += 1;
            if let Some((_, receipt)) = suites
                .accepted
                .iter()
                .zip(&suites.ids)
                .find(|(argv, _)| *argv == &test.argv)
            {
                receipts.push(receipt);
            }
        }
        let state = match (required, receipts.len()) {
            (0, _) => "unmapped",
            (_, 0) => "missing",
            (n, m) if n == m => {
                covered += 1;
                "covered"
            }
            _ => "partial",
        };
        rows.push(json!({
            "number":index + 1, "requirement":clip(&util::redact(requirement), 160),
            "state":state, "required":required, "accepted":receipts.len(),
            "receipt_examples":receipts.into_iter().take(EXAMPLES).collect::<Vec<_>>()
        }));
    }
    json!({"total":rows.len(),"covered":covered,"rows":rows})
}

#[derive(Serialize)]
struct Links<'a> {
    snapshot: &'static str,
    importer_count: usize,
    importers: Vec<&'a str>,
    related_test_count: usize,
    related_tests: Vec<&'a str>,
}

fn links<'a>(
    path: &str,
    incoming: &'a BTreeMap<String, Vec<String>>,
    snapshot: &'static str,
) -> Links<'a> {
    // An import and a test filename match can point to the same file.
    let (tests, importers): (BTreeSet<_>, BTreeSet<_>) = incoming
        .get(path)
        .into_iter()
        .flatten()
        .map(String::as_str)
        .filter(|p| *p != path)
        .partition(|p| is_test_path(p));
    Links {
        snapshot,
        importer_count: importers.len(),
        importers: importers.into_iter().take(EXAMPLES).collect(),
        related_test_count: tests.len(),
        related_tests: tests.into_iter().take(EXAMPLES).collect(),
    }
}

#[derive(Serialize)]
struct TestCounts {
    assertions_before: usize,
    assertions_now: usize,
    disabled_before: usize,
    disabled_now: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    constant_assertion_line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    quality: Option<TestQuality>,
}

fn review_source(root: &Path, path: &str, hash: &str, budget: &mut u64) -> Result<Option<String>> {
    let file = util::resolve_inside(root, path)?;
    if fs::metadata(&file)?.len() > *budget {
        return Ok(None);
    }
    let bytes = util::read_bytes_limited(&file, *budget)?;
    if sha256_hex(&bytes) != hash {
        return Err(SgError::unverified(
            "tree_changed",
            "File changed during review.",
        ));
    }
    *budget -= bytes.len() as u64;
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

impl TestCounts {
    fn weakened(&self) -> bool {
        self.assertions_now < self.assertions_before || self.disabled_now > self.disabled_before
    }

    fn read(
        root: &Path,
        path: &str,
        hash: &str,
        (assertions_before, disabled_before): (usize, usize),
        budget: &mut u64,
    ) -> Result<Option<Self>> {
        let Some(text) = review_source(root, path, hash, budget)? else {
            return Ok(None);
        };
        let quality = quality::assess(Path::new(path), &text, None);
        Ok(Some(Self {
            assertions_before,
            assertions_now: rules::assertion_count(&text),
            disabled_before,
            disabled_now: rules::disabled_count(&text),
            constant_assertion_line: quality.as_ref().and_then(|q| q.constant_line),
            quality,
        }))
    }
}

#[derive(Serialize)]
struct Change<'a> {
    path: &'a str,
    change: &'static str,
    outside_scope: bool,
    is_test: bool,
    path_risk: Risk,
    links: Option<Links<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    test_counts: Option<TestCounts>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    destructive_operations: Vec<Operation>,
    focus: &'static str,
}

impl<'a> Change<'a> {
    fn order(&self) -> (bool, bool, bool, Reverse<usize>, &'a str) {
        let attention = self.outside_scope
            || !self.destructive_operations.is_empty()
            || self.change == "left_index"
            || self.test_counts.as_ref().is_some_and(|c| {
                c.weakened() || c.quality.as_ref().is_some_and(TestQuality::needs_review)
            })
            || !self.is_test
                && (self.path_risk.at_least(Risk::Large) || self.path.ends_with(".sql"));
        let shared = self.links.as_ref().map_or(0, |l| l.importer_count);
        (
            !attention,
            self.is_test || self.path_risk == Risk::Tiny,
            self.path_risk != Risk::Critical && self.destructive_operations.is_empty(),
            Reverse(shared),
            self.path,
        )
    }
}

fn focus(row: &Change<'_>, flows: &[String]) -> &'static str {
    if !row.destructive_operations.is_empty() {
        return "Confirm the deletion scope and how to restore data after partial failure.";
    }
    if row.change == "left_index" {
        return "Confirm removal or exclusion and check remaining references.";
    }
    if row.is_test {
        return match &row.test_counts {
            Some(c) if c.weakened() => "Check which expectations were removed or disabled.",
            Some(c) if c.constant_assertion_line.is_some() => crate::assist::CONSTANT_ADVICE,
            Some(c) if c.quality.as_ref().is_some_and(TestQuality::needs_review) =>
                "Check a real public operation, including its failure path, independently of mocks and source text.",
            None => "Assertion counts unavailable. Inspect the changed cases manually.",
            _ => "Would the test fail if the public behavior broke?",
        };
    }
    if row.path_risk == Risk::Tiny {
        return "Compare the documented behavior with the public interface.";
    }
    if flows.iter().any(|s| s == "security") {
        return "Check denied access and failure paths across trust boundaries.";
    }
    if flows.iter().any(|s| s == "data" || s == "deployment") || row.path.ends_with(".sql") {
        return "Check partial failure, rollout monitoring and recovery after a rollback.";
    }
    if flows.iter().any(|s| s == "api") || row.links.as_ref().is_some_and(|l| l.importer_count > 0)
    {
        return "Check existing consumers for changed inputs, outputs and errors.";
    }
    "Check the user-visible result and a boundary or failure case.";
}

impl Engine {
    pub(super) fn change_review(&self, target: &str) -> Result<Value> {
        let mut filter = Vec::new();
        if !target.is_empty() {
            let path = util::resolve_inside(&self.root, target)?;
            if path != self.root {
                filter.push(util::relative_display(&self.root, &path));
            }
        }
        let _lock = util::RepoLock::acquire(&self.root)?;
        let (task, baseline) = self.review_inputs()?;
        let counts = baseline_test_counts(&baseline);
        // Rehash the tree before consulting evidence, even with a warm navigation cache.
        let index = index::build(&self.root, self.policy.max_file_bytes)?;
        let tree = index::tree_hash(&index);
        let receipts = evidence::for_task(&self.root, &task.id)?;
        let incoming = std::cell::OnceCell::new();
        let suites = suite_checks_with_links(
            &self.root,
            &self.policy,
            &receipts,
            &task,
            &tree,
            &index,
            &incoming,
        )?;
        let current = index::file_map(&index);
        let changed: BTreeSet<_> = current
            .keys()
            .chain(task.protected.keys())
            .filter(|p| current.get(*p) != task.protected.get(*p))
            .collect();
        let mut rows = Vec::new();
        let mut outside = 0;
        let mut unchecked_tests = 0;
        let mut budget = TEST_BYTES;
        let mut operation_budget = OPERATION_BYTES;
        let mut operation_scan_skipped = 0usize;
        let mut deletion_files = 0usize;
        for &path in &changed {
            let outside_scope = !path_in_scope(path, &task.scope);
            outside += usize::from(outside_scope);
            if !path_in_scope(path, &filter) {
                continue;
            }
            let now = current.get(path);
            let change = if now.is_none() {
                "left_index"
            } else if task.protected.contains_key(path) {
                "modified"
            } else {
                "added"
            };
            let links = if now.is_some() {
                let map = incoming.get_or_init(|| dependents(&self.root, &index));
                Some(links(path, map, "current"))
            } else {
                task.original_dependents
                    .as_ref()
                    .map(|old| links(path, old, "baseline"))
            };
            let is_test = is_test_path(path);
            let test_counts = if let Some(hash) = now.filter(|_| is_test) {
                let before = counts.get(path.as_str()).copied().unwrap_or_default();
                let observed = TestCounts::read(&self.root, path, hash, before, &mut budget)?;
                unchecked_tests += usize::from(observed.is_none());
                observed
            } else {
                None
            };
            let risk = risk::classify(std::slice::from_ref(path), &[]);
            let file = Path::new(path);
            let mut destructive_operations = Vec::new();
            if let Some(hash) = now.filter(|_| !is_test && quality::supported(file)) {
                let scan = review_source(&self.root, path, hash, &mut operation_budget)?
                    .and_then(|text| quality::operations(file, &text));
                if let Some(hits) = scan {
                    deletion_files += usize::from(!hits.is_empty());
                    destructive_operations = hits;
                } else {
                    operation_scan_skipped += 1;
                }
            }
            let mut row = Change {
                path,
                change,
                outside_scope,
                is_test,
                path_risk: risk.level,
                links,
                test_counts,
                destructive_operations,
                focus: "",
            };
            row.focus = focus(&row, &risk.flows);
            rows.push(row);
        }
        rows.sort_unstable_by_key(Change::order);
        let omitted = rows.len().saturating_sub(ROWS);
        rows.truncate(ROWS);
        let independent = &self.policy.acceptance_tests;
        let accepted_independent = independent
            .iter()
            .filter(|t| suites.accepted.contains(&t.argv))
            .count();
        let acceptance: Vec<_> = task
            .acceptance
            .iter()
            .take(EXAMPLES)
            .map(|item| clip(&util::redact(item), 160).to_owned())
            .collect();
        Ok(json!({
            "kind": "change_review",
            "advisory_only": true,
            "task_id": task.id,
            "acceptance_count": task.acceptance.len(),
            "acceptance_preview": acceptance,
            "tree": tree,
            "changed_files": changed.len(),
            "outside_scope": outside,
            "index_omissions": index.omitted,
            "review_first": rows,
            "omitted_matches": omitted,
            "test_files_over_budget": unchecked_tests,
            "files_with_deletion_signals":deletion_files,
            "operation_scan_skipped":operation_scan_skipped,
            "evidence": {
                "requirements": requirement_evidence(&task.requirements, &self.policy, &suites),
                "accepted_suites": suites.accepted.len(),
                "missing_or_invalid_suites": suites.missing.len(),
                "independent_required": independent.len(),
                "independent_accepted": accepted_independent,
                "receipt_examples": suites.ids.iter().take(EXAMPLES).collect::<Vec<_>>(),
            },
            "limits": "Static hints cover current files, including pre-existing lines. Scores do not measure execution. Only mapped independent suites count toward requirement evidence. This review cannot approve a release."
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_requirements_need_all_their_independent_selections() {
        let mut policy = Policy::default();
        for (command, labels) in [("a", vec!["A", "B"]), ("b", vec!["B", "C"])] {
            policy.acceptance_tests.push(crate::policy::AcceptanceTest {
                argv: vec![command.into()],
                requirements: labels.into_iter().map(str::to_owned).collect(),
                files: BTreeMap::new(),
                cases: Vec::new(),
            });
        }
        let suites = SuiteChecks {
            accepted: vec![vec!["other".into()], vec!["a".into()]],
            ids: vec!["suite:other".into(), "suite:a".into()],
            ..Default::default()
        };
        let labels = ["A", "B", "C", "D"].map(str::to_owned);
        let evidence = requirement_evidence(&labels, &policy, &suites);
        assert_eq!(evidence["covered"], 1);
        assert_eq!(evidence["rows"][0]["receipt_examples"], json!(["suite:a"]));
        assert_eq!(evidence["rows"][1]["state"], "partial");
        assert_eq!(evidence["rows"][2]["state"], "missing");
        assert_eq!(evidence["rows"][3]["state"], "unmapped");
    }
}
