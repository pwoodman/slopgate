# Qwen 4 benchmark for compact editing

18 December 2026, Windows x64, OpenCode 1.19.6, local `qwen4-35b-a3b` at `http://127.0.0.1:8000/v1`. The [ledger](ledger.json) identifies this executable. The [previous release](../retest/README.md) has its own measurements.

## Results

Across the three direct comparisons, both arms passed 35/36. Client time totaled 326.72 seconds with SlopGate and 430.41 seconds plain. Model steps totaled 110 versus 111, input tokens 100,632 versus 128,336 and output tokens 7,810 versus 10,505. Cache reads totaled 207,423 versus 270,928. Direct editing had two failed patch calls, both recovered. The optional comparison is separate.

Each row covers 12 attempts. A pass requires the client to finish normally and the saved function to pass the original tests. The table includes every assigned attempt. The input column excludes cache reads. A tool error is a failed call, even when the next call succeeds.

| Sample | Tools | Passed | Seconds | Steps | Calls | Errors | Input | Cache reads | Output |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Original | plain | 12/12 | 152.30 | 37 | 25 | 1 | 42,561 | 89,833 | 3,498 |
| Original | mcp | 11/12 | 110.23 | 37 | 25 | 1 | 33,418 | 69,433 | 2,127 |
| Optional | plain | 12/12 | 145.80 | 37 | 25 | 1 | 42,557 | 90,075 | 3,795 |
| Optional | mcp | 12/12 | 123.74 | 38 | 26 | 1 | 51,777 | 112,410 | 2,825 |
| Second | plain | 12/12 | 136.81 | 38 | 26 | 2 | 43,122 | 94,925 | 3,528 |
| Second | mcp | 12/12 | 107.23 | 37 | 25 | 1 | 33,736 | 70,877 | 3,077 |
| Fresh | plain | 11/12 | 141.30 | 36 | 24 | 0 | 42,653 | 86,170 | 3,479 |
| Fresh | mcp | 12/12 | 109.26 | 36 | 24 | 0 | 33,478 | 67,113 | 2,606 |

**[Original tasks, direct editing](qwen-direct.json).** The MCP arm used 21.5% fewer input tokens and 39.2% fewer output tokens. Client time fell 27.6% with the same 37 steps. The assistant saved a wrong answer on HumanEval/76. It checked the base before handling the value one, so it returned false for `(1, 1)`. This counts as a loss even though the file was saved correctly. The plain arm passed. The MCP arm also needed a retry after an ambiguous match on HumanEval/62.

**[Original tasks, optional tools](qwen-optional.json).** Both arms passed all 12. The agent used MCP once and read the file with both native and MCP tools on that attempt. Previously it used MCP on five tasks and doubled up on all five. The drop in duplicate reads tracks the drop in MCP usage. Offering the tools still increased input by 21.7% and added one step. Output fell 25.6% and client time fell 15.1%. The MCP server cannot observe native reads through standard tool calls. This comparison cannot establish a per-use speedup.

**[Second sample, direct editing](qwen-holdout-direct.json).** Both arms passed 12/12. Client time was 21.6% lower and input and output were 21.8% and 12.8% lower. SlopGate took 37 steps against 38 plain. The MCP arm needed one extra patch attempt for HumanEval/107, down from three failed patch calls across these tasks previously. The earlier holdout is now regression data.

**[Fresh sample, direct editing](qwen-fresh-direct.json).** The MCP arm passed 12/12 with no failed tool calls. Plain passed 11/12 and missed HumanEval/108. Both used 36 steps. MCP client time was 22.7% lower and input and output were 21.5% and 25.1% lower. The single discordant pair does not establish superiority (two-sided exact sign test p = 1). Across all 36 direct tasks each arm passed 35, with one exclusive win apiece. No trial timed out.

## Changes tested

* Guarded append accepts only new text, path and expected version. It preserves existing bytes and normalizes LF input for CRLF files. It rejects a stale version, conflicting edit modes or a missing file. Appending does not authorize creation, bypass scope protection or count as verification.
* When commands are disabled, compact text clients can copy a short version key for each path. It resolves to the original full SHA-256 inside the session. An unknown or evicted key requires inspection. Structured clients retain full hashes. The server still checks for concurrent changes before committing.
* Discovery advises choosing a single read path. At end of file the tool reports whether a newline is present. Ambiguous searches receive short recovery guidance. The runner now checks for explicit error codes before scanning for generic words such as hash.
* An unscored replay of HumanEval/109 on the prior release reproduced ambiguous delimiters. The old classifier could label that as a hash error because the preview contained `expected_hash`. The previous release's records were left unchanged. A development smoke run on that task was also excluded from measured comparisons.

## Design and limits

The [runner](../../../../tests/live/humaneval_pilot.py) adapts the [pinned OpenAI HumanEval data](https://github.com/openai/human-eval/tree/b9453e8f1865df0a0057a1383767caa400acfbcf) to single-file editing. It sorts the SHA-256 of `sg-v1:` followed by each task ID. The [original](control.json), [previously held-out](holdout-control.json) and [fresh](fresh-control.json) samples use ranks 1 through 12, 13 through 24 and 25 through 36. Only the third sample was new to this iteration. Training exposure is unknown. The original tasks appear twice. These are 36 distinct tasks, not 48 independent pairs.

Each pair starts in separate temporary directories with identical stubs, prompt and model. The arm order uses seed 20261218 and reverses within each pair for direct editing. Plain permits native reads and edits. Direct permits MCP inspection and guarded editing. Optional exposes the native tools plus MCP inspection, editing, task setup and verification. Shell commands and tests are unavailable to the agent. The independent grader runs the original tests in a fresh restricted Python WASI instance. The time limit is 120 seconds per client invocation.

The first fresh calibration stopped before any model calls because the isolated test environment lacked `encode_shift`, a helper from the public prompt of HumanEval/50. The fresh grader loads the original prompt separately from the candidate for test helpers and seeds Python's random module before testing. All 12 original references then passed and all 12 unfinished stubs failed. No task was substituted. The first three comparisons used the prior runner digest. Their grading behavior is retained by default. A [regression test](../../../../tests/live/test_qwen.py) checks that redefining a helper inside a candidate does not change the independent reference helper.

Client seconds include startup, ending in half-second polling intervals. Project setup, connection preflight and independent grading are outside the client timer. Some local checks and compilation overlapped the first comparison. Cache state, provider sampling and machine load were uncontrolled. Individual runs cannot establish general speed, reliability or accuracy gains. There was no billing measurement. The tests do not cover multi-file repairs or the value of running project tests.

## Verification and reruns

Use the [pilot dependencies](../README.md) and matching candidate binary. The audit recomputes order, verifies file hashes, repeats grader controls and regrades all answers. The first run may fetch pinned fixtures. The [release validation](validation.json), [Rust tests](rust.json), [client controls](automatic.json) and [process-tree checks](tree.json) are separate from live model scores.

```sh
python tests/live/test_edit_only.py
python tests/live/test_qwen.py
python tests/live/check_retest.py --compact
python tests/live/qwen_results.py
```

Run new trials with fresh filenames and the same local model.

```sh
python tests/live/humaneval_pilot.py --live --local-qwen --mcp-only --out target/direct-repeat.json
python tests/live/humaneval_pilot.py --live --local-qwen --out target/optional-repeat.json
python tests/live/humaneval_pilot.py --live --local-qwen --mcp-only --holdout --out target/second-repeat.json
python tests/live/humaneval_pilot.py --live --local-qwen --mcp-only --fresh --out target/fresh-repeat.json
```
