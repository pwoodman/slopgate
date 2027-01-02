# Reviewing a task before handoff

In a build from this checkout, start a task with `begin_task` before editing.
After edits, request a review through MCP.

```json
{"kind":"change_review"}
```

Pass that object to `probe`. The CLI equivalent is
`slopgate --json report --kind change_review`. Both use the active task's
baseline, including any edits that were already present at task start.
They refresh the local index and read existing evidence. They run no project
commands, issue no receipts and cannot approve work. Large projects can still
take time to scan.

## What to read first

1. Read `acceptance_preview` for the first three criteria, redacted and clipped
   to 160 bytes each. Compare those with the behavior the change actually exposes.
2. Check `outside_scope` and `review_first`. The list prioritizes scope
   surprises, files that left the index, sensitive paths and test concerns.
   Within comparable groups, files with more direct importers come first.
   A small change to a shared module may deserve more attention than a large
   edit to an isolated file.
3. Use `links.importers` to inspect consumers and `links.related_tests` to
   find possible regressions. Each list shows up to three distinct examples
   with the full count. Use `impact` for transitive dependencies. Imports,
   filename conventions and path risk are heuristics. Dynamic dispatch,
   aliases and re-exports can hide consumers. A test link says nothing about
   whether the test ran.
4. Read `evidence` separately. The report uses the gate's suite checks on
   the current tree. Independent suites are a subset of the accepted or
   outstanding selections. Zero missing selections can mean that no suite
   was specified. Check `accepted_suites` and the actual selection before
   claiming any test coverage. The normal verification and finish steps
   still apply.

The first eight matching files are shown. If `omitted_matches` is positive,
narrow the review with a project-relative file or directory.

```json
{"kind":"change_review","target":"src/orders"}
```

The equivalent CLI call is `slopgate --json report --kind change_review --target src/orders`.

The filter affects the rows and both source scans. The totals for changed files,
scope and evidence always cover the task. `left_index` can mean deletion,
exclusion, a binary replacement or a file growing past the size limit. For
these paths, links come from the baseline if captured by component policy.
Otherwise `links` is null. See `index_omissions` for scan limits.

## Independent evidence by requirement

`evidence.requirements.rows` uses the original requirement order. The exact
labels in the external [acceptance policy](benchmarks/specialists/README.md)
determine the mapping. Displayed labels are redacted and clipped to 160 bytes.

| State | Meaning |
| --- | --- |
| `unmapped` | No independent suite names this requirement. |
| `missing` | No mapped selection has accepted evidence for this tree. |
| `partial` | Some required selections have accepted evidence. |
| `covered` | Every selection explicitly mapped to this label has accepted evidence. |

A general suite or a matching test filename cannot supply this mapping.
Check the actual test design before concluding that a requirement is satisfied.
The report shows up to three receipt references per requirement.

## Changes that may be hard to reverse

`destructive_operations` shows up to three current line numbers per matching
file. It recognizes common SQL drops, truncation and deletion, selected bulk
delete APIs and filesystem removal calls. Check what data the operation can
reach and whether it can be recovered. A match can predate this task.

The scan has a separate 4 MiB source budget for changed, indexed non-test
files in the selected paths. `operation_scan_skipped` counts supported files
that exceeded the budget or could not be parsed. The scan covers SQL, Python,
Rust, JavaScript, TypeScript, Java, C# and Go. It can miss generated queries,
aliases, shell commands and indirect calls. It does not resolve permissions,
transaction boundaries, filters or backups.

## What does a test actually prove?

For changed test files, compare the recognized assertion and disabled-test
counts before and after the edit. The extra test source scan reads up to
4 MiB in path order. `test_files_over_budget` counts skipped files. Counts
are approximate and a reduction may be intentional.

For example, `expect(MAX_CHARS).toBe(280)` can still pass if an editor
accepts a 281-character post. Check the public operation at 280 and 281
characters and inspect what happens to a rejected post. A published constant
may also warrant its own assertion.

The report shows the first `constant_assertion_line` it recognizes in each
scanned test file. It can point to a pre-existing line. The same advisory
appears as `constant_assertion` in the file review probe, even without a task.

```json
{"kind":"review","target":"tests/post.test.ts"}
```

The check looks for single-line comparisons of uppercase names with decimal
integers in selected Python, Rust, JavaScript and TypeScript assertion forms.
It masks comments and strings. It cannot establish what a name denotes or
which behavior another test covers.

### Interpreting the test score

For supported test files, `test_counts.quality` in the task report and
`test_quality` in the file review give the same five-point heuristic.
The score is zero when no assertion survives the constant and self-comparison
checks. Otherwise the file starts with one point and earns one for each
of the following signals.

- A name or expression suggests a boundary or failure case.
- Fewer than three recognized mocking calls appear.
- No recognized source-reading helper appears.
- No recognized disabled case appears.

`concerns` explains missing signals. Unsupported languages and failed parses
have no score. A source reader may legitimately test a parser. Helpers may
hide real assertions, and an edge-case name alone can earn a point. The score
cannot establish correctness, exercise the code or change the verification gate.

## Comparing tasks

History is opt-in. Call `record_review {}` before starting the next task,
or use `slopgate --json record-review`. In a compact MCP session, first
request `probe {"kind":"specialist","target":"record_review"}`.
Read the saved results with `probe {"kind":"review_history"}` or
`slopgate --json report --kind review_history`.

Recording reads the tree and saves a local sample in
`.slopgate/review-history.json`. No suite or agent runs. Recording the same
task again replaces its sample. The file retains 20 distinct tasks, tree
hashes, timestamps, metrics, hotspot locations and rule names. It contains
no source bodies or test logs. It is advisory local state.

| Metric | How to interpret it |
| --- | --- |
| `max_branches` | Largest count of recognized decision and loop nodes in one function. Nested functions have separate counts. Inspect `branch_hotspot` before splitting a function. |
| `duplicate_bodies` | Additional occurrences of identical function bodies of at least 80 bytes after trimming outer whitespace. Renaming variables or changing inner whitespace can evade this check. |
| `import_edges`, `max_importers` | Distinct direct file dependencies and the highest incoming count among sampled modules. `shared_module` identifies one candidate for compatibility review. |

The scan considers indexed Python, JavaScript, TypeScript, Rust, Go, Java
and C# source, excluding recognized test paths and generated files.
It examines up to 512 files and 8 MiB of source, with a 2 MiB per-file cap.
Unsupported languages and ignored paths are outside the sample. A size,
encoding or parse omission increments `skipped`. The latest delta is null
unless the two most recent samples have no such omissions. Compare similar
projects and scopes. More branches or imports can be justified by new features.

Full verification remembers blocker categories even after a later fix.
When the same category occurs in two or more recorded tasks, the history
report suggests a prevention step. It shows the eight most frequent categories.
Partial checks and repeated attempts within one task cannot inflate the count.
Suggestions never edit policy. See the [ten-step benchmark](EVOLUTION_BENCHMARK.md)
for a repeatable way to compare successive solutions.

## Design notes from the talks

| Review question | Application in SlopGate |
| --- | --- |
| [Pocock on PR review](https://ai.engineer/talks/LlgiOCmFG_w-fixing-pr-bottleneck) and [Kim on review risk](https://www.youtube.com/watch?v=b2QkhmQ0sT0&t=227s) ask where human attention matters most. | Start with shared dependencies, sensitive changes and evidence. For changes that persist data, discuss recovery before rollout. |
| [Horthy on SlopCodeBench](https://www.youtube.com/watch?v=ix1qQK1IvmA&t=389s) and [his software factory rules](https://ai.engineer/talks/-NFMsM2y0Vk-12-rules-software-factory-that-doesnt-ship) raise the cost of repeated extensions. | Look at consumers before changing a shared interface. Turn recurring review mistakes into narrow, explainable checks. The [benchmark](https://arxiv.org/abs/2603.24755) evaluates successive changes. A single review cannot measure long-term maintainability. |
| [Kantan Coding on enforceable requirements](https://www.youtube.com/watch?v=ij3yt5rBbyM&t=903s) and [Pocock on writing a spec](https://www.youtube.com/watch?v=mU8WKII1gpk&t=1518s) put intent before implementation. | Keep acceptance criteria visible. Compare them with independent suite evidence and review any extra scope. |
| [Sebhastian on deployment and maintenance](https://www.youtube.com/watch?v=G-1M4zdoQ3k&t=708s) and [Weith on missed failure cases](https://www.youtube.com/watch?v=QuIrExKSn24&t=259s) extend review beyond the demo. | Ask what happens on denial, boundary inputs or partial failure. Identify production signals and a recovery plan separately from local verification. |
