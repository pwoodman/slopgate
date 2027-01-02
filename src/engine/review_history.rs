//! Explicit, local observations. Nothing here authorizes work or creates a receipt.
use super::*;

const FILE: &str = ".slopgate/review-history.json";
const WINDOW: usize = 20;
const MAX_BYTES: u64 = 256 * 1024;
const SOURCE_BUDGET: u64 = 8 * 1024 * 1024;
const MAX_FILES: usize = 512;

#[derive(Default, Serialize, Deserialize)]
struct Metrics {
    scanned: usize,
    skipped: usize,
    functions: usize,
    max_branches: usize,
    branch_hotspot: Option<(String, usize)>,
    duplicate_bodies: usize,
    import_edges: usize,
    max_importers: usize,
    shared_module: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Sample {
    task: String,
    tree: String,
    recorded_at: String,
    metrics: Metrics,
    blockers: BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
struct History {
    schema: u32,
    samples: Vec<Sample>,
}

impl History {
    fn load(root: &Path) -> Result<Self> {
        let path = util::resolve_inside(root, FILE)?;
        if !path.try_exists()? {
            return Ok(Self {
                schema: 1,
                samples: Vec::new(),
            });
        }
        let data: Self = serde_json::from_slice(&util::read_bytes_limited(&path, MAX_BYTES)?)?;
        let mut ids = BTreeSet::new();
        if data.schema != 1
            || data.samples.len() > WINDOW
            || data.samples.iter().any(|s| !ids.insert(&s.task))
        {
            return Err(SgError::fail(
                "review_history",
                "Invalid or incompatible review history.",
            ));
        }
        Ok(data)
    }

    fn record(&mut self, sample: Sample) {
        self.samples.retain(|s| s.task != sample.task);
        self.samples.push(sample);
        if self.samples.len() > WINDOW {
            self.samples.remove(0);
        }
    }

    fn summary(&self) -> Value {
        let mut occurrences = BTreeMap::<&str, usize>::new();
        for sample in &self.samples {
            for slug in &sample.blockers {
                *occurrences.entry(slug.as_str()).or_default() += 1;
            }
        }
        let mut repeats: Vec<_> = occurrences.into_iter().filter(|(_, n)| *n >= 2).collect();
        repeats.sort_unstable_by_key(|&(slug, count)| (std::cmp::Reverse(count), slug));
        let suggestions: Vec<_> = repeats.iter().take(8).map(|&(slug, count)| {
            let action = match slug {
                "contract_change" => "Check existing callers before accepting a public signature change.",
                "missing_behavioral_tests" | "tautologies" | "always_pass" =>
                    "Require an observable result and a failing boundary example for this change type.",
                "weakened_assertions" | "disabled_tests" =>
                    "Require a reason for removed expectations and newly skipped cases.",
                "duplication" => "Review repeated logic for a shared implementation.",
                _ => "Turn a recurring blocker into a project-specific review rule with a counterexample.",
            };
            json!({"rule":slug,"tasks":count,"suggestion":action})
        }).collect();
        let delta = match self.samples.as_slice() {
            [.., previous, latest]
                if previous.metrics.skipped == 0 && latest.metrics.skipped == 0 =>
            {
                let a = &previous.metrics;
                let b = &latest.metrics;
                let diff = |x: usize, y: usize| {
                    i64::try_from(x).unwrap_or(i64::MAX) - i64::try_from(y).unwrap_or(i64::MAX)
                };
                json!({
                    "scanned":diff(b.scanned,a.scanned),
                    "functions":diff(b.functions,a.functions),
                    "max_branches":diff(b.max_branches,a.max_branches),
                    "duplicate_bodies":diff(b.duplicate_bodies,a.duplicate_bodies),
                    "import_edges":diff(b.import_edges,a.import_edges),
                    "max_importers":diff(b.max_importers,a.max_importers)
                })
            }
            _ => Value::Null,
        };
        json!({
            "advisory_only":true, "recorded_tasks":self.samples.len(),
            "latest_delta":delta, "recurring_blockers":suggestions,
            "limits":"Deltas compare the last two complete samples of supported indexed source. Growth can reflect new features. Only blockers from full checks are counted."
        })
    }
}

fn display(path: &str) -> String {
    clip(&util::redact(path), 160).to_owned()
}

fn function(node: tree_sitter::Node<'_>) -> bool {
    matches!(
        node.kind(),
        "function_definition"
            | "function_item"
            | "function_declaration"
            | "method_declaration"
            | "method_definition"
            | "function_expression"
            | "arrow_function"
            | "constructor_declaration"
            | "local_function_statement"
    )
}

// Walk once. Nested functions get their own count, not their enclosing function's.
fn measure_file(
    metrics: &mut Metrics,
    bodies: &mut BTreeSet<String>,
    path: &str,
    source: &str,
    tree: &tree_sitter::Tree,
) {
    let mut cursor = tree.walk();
    let mut branches = Vec::new();
    loop {
        let node = cursor.node();
        if function(node) {
            metrics.functions += 1;
            branches.push(0usize);
            if let Some(body) = node.child_by_field_name("body") {
                let text = source[body.byte_range()].trim();
                if text.len() >= 80 && !bodies.insert(sha256_hex(text.as_bytes())) {
                    metrics.duplicate_bodies += 1;
                }
            }
        } else if matches!(
            node.kind(),
            "if_statement"
                | "elif_clause"
                | "if_expression"
                | "conditional_expression"
                | "ternary_expression"
                | "while_statement"
                | "while_expression"
                | "for_statement"
                | "for_in_statement"
                | "for_expression"
                | "except_clause"
                | "catch_clause"
                | "match_arm"
                | "switch_case"
                | "expression_case"
                | "case_clause"
                | "switch_section"
        ) {
            if let Some(count) = branches.last_mut() {
                *count += 1;
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            let leaving = cursor.node();
            if function(leaving) {
                if let Some(count) = branches.pop().filter(|n| *n > metrics.max_branches) {
                    metrics.max_branches = count;
                    metrics.branch_hotspot =
                        Some((display(path), leaving.start_position().row + 1));
                }
            }
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

fn measure(root: &Path, index: &Index) -> Result<Metrics> {
    let mut result = Metrics::default();
    let mut bytes = SOURCE_BUDGET;
    let mut bodies = BTreeSet::new();
    let mut included = BTreeSet::new();
    for file in &index.files {
        if file.generated || is_test_path(&file.path) {
            continue;
        }
        let path = Path::new(&file.path);
        let lang = if path.extension().is_some_and(|ext| ext == "tsx") {
            "tsx"
        } else {
            parse::language_of(path).unwrap_or("")
        };
        if !matches!(
            lang,
            "python" | "rust" | "javascript" | "typescript" | "tsx" | "java" | "go" | "csharp"
        ) {
            continue;
        }
        if file.skipped.is_some()
            || file.bytes > bytes
            || file.bytes > 2_097_152
            || result.scanned + result.skipped >= MAX_FILES
        {
            result.skipped += 1;
            continue;
        }
        let raw = util::read_bytes_limited(&util::resolve_inside(root, &file.path)?, bytes)?;
        if sha256_hex(&raw) != file.hash {
            return Err(SgError::unverified(
                "tree_changed",
                "Source changed during review.",
            ));
        }
        bytes -= raw.len() as u64;
        let Ok(source) = std::str::from_utf8(&raw) else {
            result.skipped += 1;
            continue;
        };
        let Some(tree) = crate::grammar::parse_bounded(lang, source, std::time::Instant::now())
            .filter(|tree| !tree.root_node().has_error())
        else {
            result.skipped += 1;
            continue;
        };
        result.scanned += 1;
        included.insert(file.path.as_str());
        measure_file(&mut result, &mut bodies, &file.path, source, &tree);
    }
    for (target, sources) in dependents(root, index) {
        if !included.contains(target.as_str()) {
            continue;
        }
        let count = sources
            .iter()
            .map(String::as_str)
            .filter(|p| *p != target.as_str() && included.contains(*p))
            .collect::<BTreeSet<_>>()
            .len();
        result.import_edges += count;
        if count > result.max_importers {
            result.max_importers = count;
            result.shared_module = Some(display(&target));
        }
    }
    Ok(result)
}

impl Engine {
    pub(super) fn review_history(&self) -> Result<Value> {
        let history = History::load(&self.root)?;
        let mut report = history.summary();
        report["samples"] = json!(history.samples);
        Ok(report)
    }

    pub fn record_review(&self) -> Result<Value> {
        let _lock = util::RepoLock::acquire(&self.root)?;
        let (task, _) = self.review_inputs()?;
        let mut history = History::load(&self.root)?;
        let index = index::build(&self.root, self.policy.max_file_bytes)?;
        let tree = index::tree_hash(&index);
        let metrics = measure(&self.root, &index)?;
        if index::tree_hash(&index::snapshot(&self.root, self.policy.max_file_bytes)?) != tree {
            return Err(SgError::unverified(
                "tree_changed",
                "Project changed during review.",
            ));
        }
        history.record(Sample {
            blockers: crate::review::seen_blockers(&self.root, &task.id)?,
            task: task.id,
            tree,
            metrics,
            recorded_at: util::rfc3339_now(),
        });
        let bytes = serde_json::to_vec(&history)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(SgError::fail(
                "review_history",
                "Review history exceeds the size limit.",
            ));
        }
        util::atomic_write(&util::resolve_inside(&self.root, FILE)?, &bytes)?;
        let mut report = history.summary();
        report["recorded"] = json!(history.samples.last());
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommendations_count_distinct_tasks_and_expire() {
        let mut history = History {
            schema: 1,
            samples: Vec::new(),
        };
        let sample = |n: usize| Sample {
            task: format!("task-{n}"),
            tree: "tree".into(),
            recorded_at: String::new(),
            metrics: Metrics::default(),
            blockers: if n < 2 {
                BTreeSet::from(["contract_change".into()])
            } else {
                BTreeSet::new()
            },
        };
        history.record(sample(0));
        history.record(sample(0));
        assert_eq!(history.summary()["recurring_blockers"], json!([]));
        history.record(sample(1));
        assert_eq!(history.summary()["recurring_blockers"][0]["tasks"], 2);
        for id in 2..=WINDOW {
            history.record(sample(id));
        }
        assert_eq!(history.samples.len(), WINDOW);
        assert_eq!(history.summary()["recurring_blockers"], json!([]));
    }
}
