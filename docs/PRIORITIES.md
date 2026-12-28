# SlopGate priorities

The [RC2 review](benchmarks/rc2/README.md) covers staging cost, cache recovery,
stateful checks, small-model sessions and client discovery. Automatic repair
remains opt-in. Use larger matched trials on unfamiliar projects before widening it.

The [behavior report](benchmarks/behavior/README.md) covers the 12 behavior and analysis tools.
The [review report](benchmarks/review/README.md) covers ranks 5 through
15, 17 and 21. See [independent acceptance](benchmarks/specialists/README.md)
for the previous specialist tools.

## Remaining work

| Priority | Next verification target |
| --- | --- |
| High | Follow imports through re-exports, path aliases and shadowed names. Compare findings against native type checkers. |
| High | Extend the bounded TypeScript and Go probes to stateful services. Evaluate async repairs on unseen requirements. |
| Medium | Exercise lifecycle warnings against real engine scenes and prefab links. |
| Medium | Repeat the paired local pilot on a larger set of functions and classes with varied context limits. |

## Historical design and trials

The following notes describe earlier implementations and proposed experiments.
Use the current report above for measured behavior.

### Follow-up changes

The [automatic workflow trial](benchmarks/routing/README.md) evaluates the launcher with native tools available. The gate now probes ordering before encoding for simple Python pair comprehensions and one-sided limits on numeric fallbacks. SQLite checks recognize unqualified conflict suppression and generic unique-error message catches on constrained tables. These checks cover selected syntax patterns. Equivalent rewrites, dynamic SQL and unknown schemas remain outside their guarantees.

### Implemented scope

The [repair report](benchmarks/repairs/README.md) evaluates the combined workflow. Its scores cannot isolate the effect of individual features.

| Priority | Shipped behavior | Limit |
| --- | --- | --- |
| 1 Critical | Per-task findings survive partial checks and reconnects. Finish verifies the ledger digest. | Rule, path, line and source hash identify blockers. Moving a line can create a second entry until a full green verification. |
| 2 Critical | Strict Python unittest replay checks original failures and records changed executable lines. Boundary probes also target JavaScript, Go, Rust and Java expressions. | Main-thread tracing includes imports. A hit alone cannot prove intent. Probe generation depends on syntax and runner support. |
| 3 Critical | Compare baseline JSON schema fields and check positional arity of simple directly imported Python functions. | Root properties of captured .schema.json files only. Dynamic calls and ambiguous changes require review. |
| 4 High | Three matching full failures flag a stall across inspections and restarts. | The agent can still retry. The gate never approves a stalled verification. |
| 5 High | OpenCode launchers load an in-memory duplicate read filter. Repair sessions accept short version guards. | A second tool call still costs time. Only recognized, identical rendered content is compacted. |
| 6 High | Request inspect with outline=true for bounded signatures and ranges. Some truncated reads include a small map of remaining symbols. | Parser coverage varies. Read exact lines before editing. |
| 7 Medium | Blockers can show a redacted excerpt capped at 96 characters alongside the next action. | Missing source or an unavailable line yields no excerpt. |
| 8 Medium | One in-process rule result is keyed by analysis, tree, task and policy. | Discovery, execution, receipts and file checks stay fresh. No measured speedup attributed to caching alone. |
| 9 Medium | Paired repairs include setup, grading, latency distribution, calls, model steps, faults and token counters. | A single run per ticket and arm. Missing counters stay unknown. |

### Original design goals

The goals below include extensions beyond the current scope. The [Qwen trials](benchmarks/pilot/compact/README.md) measured single-file editing. They did not evaluate these proposals. The linked examples are from [CodeSheriff](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/README.md) at a fixed revision. No third-party source was incorporated.

### Critical

1. **Keep unresolved findings open until the relevant check passes.** Extend existing receipts with a [finding ledger](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/src/quality_gates/review/ledger.py#L13-L53). Bind the rule, file version, policy and stable symbol to each finding. When a later check skips the file or lacks its tool, show `not rechecked`. Only fresh evidence can close the finding. Test a failing file followed by an unrelated green partial scan, then a real repair.
2. **Prove changed behavior with a failing control.** Extend strict replay to more test runners. Combine [changed-line coverage](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/src/quality_gates/gates/coverage.py#L137-L188) and [impact-selected test evidence](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/src/quality_gates/review/evidence.py#L15-L61) with a check that the regression test fails on the original code and passes after repair. Exercise edge cases such as equal inputs and boundary values. Reject stale coverage, skipped assertions and tests that pass against both versions. Report unavailable evidence explicitly.
3. **Detect broken callers and public contracts.** Extend the existing dependency graph with [cross-file signature checks](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/src/quality_gates/review/invariant.py#L156-L225) and [schema comparisons](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/src/quality_gates/gates/contract.py#L148). Block a demonstrated incompatible change. Keep uncertain dynamic calls advisory. Test a removed parameter, an unchanged downstream consumer, a renamed required field and a backward-compatible optional field.

### High

4. **Stop retries when the same blockers remain.** Use a stable digest of normalized blockers and the next action, extending the existing repeat detector across tools and reconnects. Adapt [stall detection](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/src/quality_gates/oracle.py#L76-L120) with a deterministic digest. Test alternating inspect, patch and verify calls, shuffled output and genuine progress. Return one escalation reason after the threshold. Never auto-accept a stalled task.
5. **Choose one read and edit path per file version.** Extend [incremental review](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/src/quality_gates/review/incremental.py#L48-L81) to the OpenCode client boundary. A client that knows the exact bytes already read can pass the original digest with an edit. If it cannot, require a fresh guarded read or stay with the native editor. Test that no unchanged source is sent twice and that an intervening user edit always stops the write.
6. **Set a context budget before returning source.** Use existing parsers to retain relevant bodies, nearby types and public signatures, following [syntax-aware pruning](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/src/quality_gates/review/ast_prune.py#L15-L95). Mark omissions and keep exact reads available for edits. Compare total tokens, repeated fetches and task accuracy against exact-range reads on large repositories.

### Medium

7. **Attach one actionable, source-backed repair to each blocker.** Adapt the [finding format](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/src/quality_gates/review/contract.py#L26-L62) and [citation validation](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/src/quality_gates/review/invariant.py#L225-L257). Return a verified location, concise reason and permitted next check. Test deleted files, shifted lines and commands denied by policy.
8. **Cache deterministic checks with complete invalidation.** Extend current indexing with [tool-aware cache keys](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/src/quality_gates/result_cache.py#L26-L114). Include source, configuration, dependencies, policy and executable identity. Benchmark cold and warm runs. Changing any declared input must invalidate the result. Never substitute cached output for required fresh execution.
9. **Measure the whole agent session.** Extend [cost and latency accounting](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/src/quality_gates/review/cost.py#L49-L106) to include setup, tool discovery, retries, grading, cache reads and model steps. Repeat paired runs under randomized order. Report median, p95, completion and tokens per correct task. Keep missing counters unknown. No extrapolation from character counts to billed tokens.

### Benchmark integrity

CodeSheriff's [AACR evaluation function](https://github.com/pwoodman/codesheriff/blob/de7d4960d8d3787feb6b39e1cd38d8977853cba2/src/quality_gates/review/aacr_bench.py#L417-L489) constructs predefined findings for named cases. This can test scoring logic. It cannot demonstrate that a live reviewer independently discovered those defects. Keep scoring fixtures separate from measured predictions. For live review, freeze the task split and reference labels before collection, retain every prediction and score false positives on clean changes as well as missed defects.
