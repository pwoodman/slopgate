# SlopGate performance review · 24 December 2026

**Start with the cost of staging a repair. Make stateful correctness the condition for expanding automatic repair.** The first change should shorten every staged attempt on larger projects. The second should keep a public test pass from giving users too much confidence in an incorrect edit.

This review covers the local Windows server and the opt-in [scoped Python workflow](../../SCOPED_REPAIR.md). Server timings are new. Model outcomes come from saved OpenCode sessions. [Measurements](measurements.json) include the raw timing samples, aggregate grades and input hashes. The targets below are proposed engineering goals.

## 1. Critical · Reduce the cost of disposable test copies

The same one-line fix and two unittest cases ran in temporary projects. Only the number of unrelated Python files and the location of the project varied. Each completed cell shows the median of five calls after a warmup, through a persistent MCP server. The patch column includes staged verification and the save. The last column times the separate check on the saved version. There was no model or network call.

| Project drive | Indexed files | Staged patch | Post-save check |
|---|---:|---:|---:|
| D, workspace | 2 | 1.46 s | 0.39 s |
| D, workspace | 100 | 18.75 s | 0.46 s |
| D, workspace | 1,000 | First call exceeded the 120 s driver limit | Unreached |
| C, Windows temp | 2 | 0.83 s | 0.25 s |
| C, Windows temp | 100 | 1.39 s | 0.24 s |
| C, Windows temp | 1,000 | 7.78 s | 0.30 s |

[Replay](../../../src/replay.rs#L283) creates a fresh copy for the failing baseline, the candidate and the confirmation of an improvement. Each copy uses [atomic_write](../../../src/util.rs#L167), which calls `sync_all` for every file. A 100-file successful candidate therefore incurs 300 synchronized file writes just to populate the copies.

A separate Python experiment created, wrote and renamed 24 small files per batch. Across four batches per condition, adding a disk sync increased the median batch time per file from 0.53 to 53.78 ms on D and from 0.94 to 1.50 ms on C. On D, 294 extra syncs at that incremental cost would account for about 15.7 s of the observed 17.3 s increase. This estimate makes sync the first hypothesis to test. The measurements cover one machine with other workloads and two physical drives.

**Next change** — Use a dedicated writer for fresh files inside private, disposable copies. Create files exclusively, check all writes and close them before execution. Preserve path checks, before-and-after hashes, independent copies, both candidate passes, and durable atomic writes for user files and receipts. Measure copy, snapshot, runner and cleanup phases separately. Check cancellation while copying and fail early on the existing 4,096-file and 64 MiB limits.

**Exit test** — Aim for a median below 3 s at 100 files and 15 s at 1,000 on D with this fixture. Require unchanged originals on rejected, stale, cancelled and interrupted attempts. Repeat on both drives with alternating run order.

## 2. Critical · Turn stateful failures into reliable repairs

| Archived comparison | Native correct | MCP correct | Native / MCP incorrect saves |
|---|---:|---:|---:|
| Qwen3 0.6B, 51 familiar tasks | 0/51 | 38/51 | 5 / 0 |
| DeepSeek and Hy4, seven tasks each | 11/14 | 7/14 | 0 / 0 |
| Targeted follow-up, three distinct stateful tasks | 4/5 | 2/5 | 1 / 2 |
| Solar and Liquid with interaction checks, four distinct tasks | 1/7 | 1/7 | 3 / 0 |

These panels overlap and use different plugin revisions, limits and model settings. Keep them separate. The local trial used archived controls. In the hosted comparisons only MCP could test during editing. Correctness includes reserved grading and scope checks. An unchanged file earns no repair credit.

Qwen solved **36/45 functions and 2/6 classes**. Both class successes used an ordered-collection proposal. In the targeted hosted follow-up, two repairs passed all three public cases but only 8/12 and 3/12 reserved cases. They mishandled competing guards and state across multiple readings. Later [interaction checks](../../../tests/live/paired/interaction_cases.py) caught both on replay. The seven-pair live comparison preserved three files that native editing broke, but median time was 25.89 s with MCP versus 8.80 s native. Both sides made 29 tool attempts.

**Next change** — Prioritize the first divergent operation, expected versus observed state, and the method that last changed it. Use an independent project-supplied transition rule where available. Exercise simultaneous guards, rejected writes, recovery and multi-method updates. Keep public success distinct from independent acceptance. Use the two historical bad saves as regression controls and reserve unseen tasks for judging gains.

## 3. High · Recover sessions that never apply a fix

The 13 local misses split into six displayed suggestions with no tool call, two context-compaction errors before an action and five unsuccessful manual editing sessions. All 38 successful sessions used a proposal ID. This association also reflects which tasks the suggestion engine can handle. Some final messages claimed success without a save.

In four Solar MCP sessions, 4 of 15 patch attempts received “No active edit” while another patch was in flight. Patch calls occupied 51.73 of 91.32 seconds after merging overlapping intervals. In the earlier 14-pair panel, all seven MCP misses coincided with an output limit (four) or provider quota (three). Those limits confound any estimate of model ability.

**Next change** — Expose one pending edit decision per version, group dependent edits in one request, and tell the client when an edit is already running. Require a fresh version and matching test receipt for a success indicator. When a proposal was shown and the model stopped, surface the unapplied proposal for review. Preserve explicit approval. Track no-action, invalid edit, verification failure and provider interruption separately.

## 4. High · Restore performance and release checks

- [The scale test](../../../tests/scale.py#L26) failed at 100 files with a missing `index.v2.cache`. [The Rust corruption test](../../../tests/coverage.rs#L130) also writes that unused file. [The active cache](../../../src/index.rs#L115) uses a v3 manifest and shards. A separate 100-file probe passed same-size, same-time editing, rename and recovery after corrupting a real shard and the manifest separately. Update both tests, count manifest plus shard bytes, and run the small case on every pull request. Keep 10k and 100k comparisons in the extended job.
- [CI](../../../.github/workflows/ci.yml#L82) leaves scale testing to manual dispatch and omits the scoped plugin and staged integration suites. Add those suites to the normal job. The local run passed 81 Node tests across four files, five scoped integration groups, eight generalization tests, three bridge tests, three recovery tests, the suggestion regression, self-test and five quick protocol checks.
- The [build record](../../../BUILD_STATE.md) names package `c55cff7e6855`. The measured executable `99dc296096b2` matches the recent hosted trial manifest. Both advertise 1.4.0-rc.1. The recorded package lacks the scoped plugin. Two Rust files have later modification times than the measured executable, and the current plugin differs from the Solar snapshot. Rebuild and pin the binary, plugin, test configuration and evidence together before publishing results.

## Lower priority · Navigation and discovery

The same [latency driver](../../../tests/latency.py) checked 10,000 small files, 25 warm samples per operation and dependency invalidation. The two release runs bracketed the package run.

| Measurement | Recorded package | Local release, two runs |
|---|---:|---:|
| Cold impact | 7.47 s | 7.25–7.75 s |
| Warm impact p95 | 8.20 ms | 4.99–6.43 ms |
| Range read p95 | 0.55 ms | 0.60–0.70 ms |
| Partial static verification p95 | 551 ms | 605–710 ms |
| Idle working set | 114 MiB | 62 MiB |

Investigate cold startup and partial verification after staging. The samples are too few to call a regression. The partial check covers a 250-file scope after one edit and runs no project tests.

With ten tools after initialization, discovery grew from 5,541 bytes to 12,295 for OpenCode and 13,168 for Codex. The OpenCode `patch_exact` entry grew from 1,246 to 5,619 serialized bytes, about 65% of the overall increase. Test smaller client-specific schemas only after measuring what reaches the model. Wire bytes alone do not establish token cost.

## Decision for the next comparison

Freeze one build and fresh tasks before tuning. Pair the same prompts, test access, limits and model settings in alternating order. Include a native-with-tests control. Report strict repairs, wrong saves, unchanged files, client failures, p50 and p95 wall time, and total time and uncached tokens per independently correct repair across all attempts. Keep free-tier failures in the overall result and show clean completions separately. Expand automatic routing only if it improves correct repairs or reduces wrong saves at an acceptable time cost on unseen tasks.

The [local trial report](../../../target/repair-20261223-2344/small_only.md), [hosted trials](../../../target/repair-20261223-2344/FREE_RESULTS.md), [interaction results](../../../target/repair-20261223-2344/INTERACTION_RESULTS.md) and [local timing scripts](../../../target/perf-review-20261224/) live under the ignored build directory. The adjacent measurements file preserves aggregates without prompts or raw transcripts.
