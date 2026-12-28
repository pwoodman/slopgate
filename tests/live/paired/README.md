# Qwen4 with optional SlopGate access

The current pilot measures automatic SlopGate checks against the same model with task tools only. Run 4 measured optional model-selected tools. Use it to investigate mistakes and costs. Each pair gets the same messages, task tools, sampling settings and limits. The order alternates within each suite. The model has no general shell. Sessions and fixture directories are fresh. Timing includes setup, inference, tool use and grading. The local server stays warm with prompt caching disabled. A single pass cannot establish variance or a causal effect of choosing a particular tool.

## Coverage

| Subset | Pairs | Local grading rule |
|---|---:|---|
| [BFCL v4](https://github.com/ShishirPatil/gorilla/tree/main/berkeley-function-call-leaderboard) | 40 | Simple Python and multiple choices, one matching function with accepted primitive arguments. Strict values can differ from the official AST grader. |
| [LiveCodeBench](https://github.com/LiveCodeBench/LiveCodeBench) | 28 | Execution v2. Predict a typed Python literal. This measures tracing, with no solution generation. |
| [RepoBench](https://github.com/Leolty/repobench) | 11 | Python cross-file-first, stripped exact next line with related snippets bundled into a second file. |
| [Aider Polyglot](https://github.com/Aider-AI/polyglot-benchmark) | 6 | One Python submission per exercise. All upstream tests must pass with the reference count. No feedback retry or other languages. |
| [tau-bench](https://github.com/sierra-research/tau-bench) | 2 | Adapted retail cancellations with deterministic confirmation. Compare changed order IDs and reasons. Inspect policy events separately. |
| Unity | 14 | Seven bug and seven clean snippets. Lifecycle, callback ownership, physics, repeated searches, missing Camera and null prefab reference. Static classification only. |
| SlopGate knockout | 6 | Detect whether tests would catch a disabled function. The tool can run only the fixed local fixture test command. |

These are diagnostic samples selected for size and compatibility. No leaderboard comparisons. In run 4 BFCL and retail exposed a distractor probe. The current adapter skips unrelated tools. The general SlopGate catalog, autonomous patching and engine execution remain outside this experiment.

Run `python tests/live/paired/queue_external.py` to stage five task IDs each for [SWE-bench Verified](https://www.swebench.com/SWE-bench/guides/evaluation/), [SWE-bench Pro](https://github.com/scaleapi/SWE-bench_Pro-os), [Terminal-Bench](https://github.com/harbor-framework/terminal-bench) and [OSWorld](https://github.com/xlang-ai/OSWorld). This writes target/q4study/external.json and lists detected executables. On Windows run `./tests/live/paired/provision.ps1` with uv to create separate pinned Harbor and SWE-bench environments, check dependencies, smoke-test both CLIs and record readiness.json under target/q4study/external. This leaves system virtualization and cloud accounts untouched. External execution adapters are pending. Repository tests need isolated Linux images, a patch agent and independent graders. Terminal tasks need Harbor with a sandbox. Desktop tasks need a resettable VM and a visual agent. Never count missing environments as failures. For each future attempt record image or snapshot digest, reset result, patch or action transcript, grader revision, assertion outcomes, setup and test times. Keep gold patches and graders outside agent-visible files.

## Reproduce from the project root on Windows

Use Python 3.11+ with a built target/release/slopgate.exe and a compatible llama.cpp server. The original pilot used b13418, Qwen4-35B-A3B-UB-Q4_K_XL.gguf and 12 GPU layers. Set $model and $server to absolute local paths.

```powershell
python -m pip install --target target/q4study/deps -r tests/live/paired/requirements.txt
python tests/live/paired/sources.py
python tests/live/paired/prepare.py $model
python tests/live/paired/trial.py --out target/q4study/dry
python tests/live/paired/trial.py --out target/q4study/new --model $model --server $server --layers 12 --minutes 425 --live
```

Use a fresh output directory each time. Preserve the fixture cache for exact replay. The fetcher records hashes for public inputs, including mutable dataset rows. Compare them with the original manifest before comparing runs. The model hash is cached and subsequently checked by name, size and timestamp. Recompute it after model changes.

The live calibration waits up to five minutes. Check calibration.json for READY, exactly one echo call with value apple and nonzero usage. Then in a second terminal run

```powershell
New-Item -ItemType File target/q4study/new/approved
python tests/live/paired/insights.py target/q4study/new --watch
```

The watcher refreshes RESULTS.md every 45 seconds. Creating a file named stop in the run directory stops after a pair. The runner checks the remaining budget before each pair. Inspect end.json and stderr for completion. After exit run `python tests/live/paired/report.py target/q4study/new` and `python tests/live/paired/insights.py target/q4study/new` to regenerate reports. Use ordinary Python with assertions enabled.

## How to use the measurements

1. Check controls.json, summary.json and attempts.jsonl for missing usage, infrastructure problems, unpaired tasks, timeouts and truncation. The mock pipeline directory is excluded. Server RSS samples omit separate GPU memory.
2. Compare discordant pairs in pairs.csv. Read the original tool menu, model choices and full versus delivered replies in each trace. A failed call counts as attempted use. Distinguish argument rejection, irrelevant selection, poor diagnostics, ignored useful evidence and exhausted steps. Check both incorrect answers before attributing a regression to SlopGate.
3. Compare initial prompt token counts for schema cost, subsequent requests for tool round-trip cost and tool_s for execution. Inspect repeated calls, incorrect probe kinds and clipping. Compare each suite independently.
4. Reuse the same frozen inputs on a changed build. Keep separate holdouts before tuning. Store the entire run outside target before cleaning build products. Manifests include answer keys, traces include benchmark content and retail fields, and process.json includes machine paths. Keep raw data local.

The WASI grader exposes only read-only Python libraries and a temporary exercise directory with memory and fuel limits. Hidden answers are excluded from prompts. The preflight verifies reference and stub behavior, checks accepted and rejected answers, exercises the real MCP and compares mock telemetry with recorded events. Preflight shadow calls never appear in the agent conversation.

For a private, checksummed snapshot run `python tests/live/paired/archive.py target/q4study/new qwen4-new.zip --wait`. The archive preserves raw evidence, inputs and scripts after the runner exits, without model weights or platform binaries. Keep it private. Extract it into a separate copy for replay. Use the original built SlopGate binary identified by the manifest and install the pinned Python dependencies before rebuilding the WASI directory with sources.py.

Run `python tests/live/paired/sensitivity.py target/q4study/new --watch` for SENSITIVITY.md and diagnostics.csv. These isolate pairs affected by token limits, step or time limits, missing usage and fixture denials. SlopGate specialist schemas can advertise optional fields that this pilot's local execution gate refuses. Separate gate errors from errors returned by SlopGate.

## Historical run 4 revision

Run 3 stopped during the twentieth pair when the server could not parse generated function arguments. Its results are separate. The revised harness constrains specialist schemas to the allowed fixture fields, raises short generation limits to 384 tokens (512 for retail), and reserves the last request for text when a task has no native functions. A response that the server identifies as malformed tool arguments is recorded as a failed attempt with missing usage. Other infrastructure failures remain fail-fast. The original 107 prompts, tasks, pairing order and graders are unchanged. The timed revision used 413 minutes.

## Current routed protocol

Add `--fresh` to both dry and live commands to select 38 holdout cases. Omit it to replay the 107 cases with the revised protocol. The holdout adds 8 Unity, 4 knockout, 8 BFCL, 8 execution, 4 repository, 4 editing and 2 retail tasks. The custom and retail tasks reuse templates. The runner rejects repeated IDs or prompts across sets. The original optional-menu code remains archived in the run 4 zip.

Both arms share the same system and user prompts before evidence. SlopGate is called automatically for Unity file inspection, isolated knockout tests and related-file symbols. For editing, only failure of a fixed public example triggers a syntax check in the MCP arm. Neither arm sees hidden grading results before submitting. A public example failure allows one complete rewrite in either arm. Both arms skip SlopGate for BFCL, retail and literal prediction. This tests the routing adapter and engine together. Per-request messages record exactly what the model received. The MCP columns count automatic checks including those returning no useful hint.

The model must emit a single classification label using constrained decoding. Execution tasks accept a single Python literal or an explicitly delimited FINAL field on the last line. Multiple fields or arbitrary trailing prose do not qualify. A malformed response gets at most one format retry. Original direct-answer results remain available separately. No fallback searches outputs for the expected value.

Run `python tests/live/paired/compare.py target/q4study/replay1 --baseline target/q4study/run4` for identity checks and paired totals. Omit the baseline for fresh tasks. The direct metric applies the original literal rule to the final response under the new instructions, so comparisons include prompt and retry changes. For the current prompt a valid FINAL field alone can explain a direct-rule failure. Report those separately from wrong values and invalid formats. The exploratory last-line rule in the earlier pilot has no role in scoring.

## Diagnostic repair experiment

Run `python tests/live/paired/repair.py target/q4study/repair-new --live` after both routed runs. Override --original and --fresh with the corresponding run folders if needed. This separate experiment requires matching original submissions and does not modify them. It verifies reference counts in two disjoint method partitions and the unmodified suite. Only cases failing the public subset get one further turn. The MCP arm receives selected public spans. All grading uses the WASI sandbox. The result is recorded in repairs.jsonl with its digest in end.json. See [routed results](ROUTED_RESULTS.md).

## Coordinated repair experiment

Run `python tests/live/paired/coordinated.py target/q4study/coordinated-new --live` with the local model and WASI setup above. Live runs default to three new exercises covering stock transfers, job selection and length-prefixed frames. Use `--group regression` for the strengthened parcel board, sample window and table bookings exercises, or `--group all` for both sets. Without `--live`, deterministic controls cover both sets by default. Use `--binary` to select a different SlopGate build.

Each exercise and seed uses three independent workspaces with rotating arm order. All initial prompts share the specification, starter, public examples and failure summaries with timing and runner output removed.

| Arm | Additional initial input |
|---|---|
| `plain` | None |
| `mcp` | Up to 420 bytes of ranked suspects, call links and a state change, return or exception from one reproduced public failure |
| `mcp_contracts` | The same compact evidence plus additional public contract checks and outcomes as space allows |

The runner uses the local server's tokenizer to keep the initial user message within 1.5 times the plain arm's length. The recorded probe fields and bounded runtime trace stay in `attempts.jsonl`. To inspect them later without inference or grading, use `python tests/live/paired/coordinated.py target/q4study/coordinated-new --show-trace stock_transfer 43 mcp`.

All arms use the same guarded patch, 640-token reply limit and WASI public gate, including every public contract check. Each accepted bundle must fix at least one case, preserve all existing passes and avoid turning an assertion failure into an error. After a partial improvement, the runner repeats the public suite. Matching outcomes and tracebacks allow one more bundle against the retained source. The prompt shows one remaining failure including its public method and diagnostic. A rejected retry leaves the first improvement intact.

The runner freezes all submissions before grading their reserved and full suites. Each row in `attempts.jsonl` contains the selected source and a `turns` list with the requests, responses and patch decisions. In `end.json`, `by_exercise` and `overall` show paired full-suite wins, losses and ties, suite passes, token costs, retries and elapsed repair time. The report tracks the initial prompt ratio and the ratio including retries separately. Unequal retry counts can push cumulative prompt usage over the target. Seeds repeat the same exercises. Compare arms within the same run because the public partitions and renderer have changed.
