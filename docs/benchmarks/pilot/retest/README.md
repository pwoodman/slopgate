# Qwen 4 retest with command-aware discovery

18 December 2026 on Windows x64. OpenCode 1.19.6 used the local `qwen4-35b-a3b` endpoint at `http://127.0.0.1:8000/v1`. The [validation report](validation.json) records the executable SHA-256. The [original experiment](../README.md) used a different binary.

## What changed

A diagnostic replay of HumanEval/76 on the previous build showed a patch request with `finish=true` but no verification, a retry with verification but no command, then a disallowed command. That sequence demonstrates a failure mode. The older traces cannot establish the exact cause of every patch failure.

With an empty command allowlist, the general MCP catalog now removes the runner and patch execution flags. Compact discovery requires the search and replacement text. Forbidden combined requests fail before editing. Text clients get concise conflict guidance, plus a stop message for repeated identical verification output or the same patch error on the same path. The server still checks file hashes, unique matches, policy and fresh evidence. A missing behavioral test can still block acceptance. A saved edit is never a test receipt.

HumanEval/76 was also used for an unscored post-change smoke check. The original 12 tasks are regression data. Only the next 12 were held out from this tuning process.

## Results

Each row covers 12 attempts. Input, cache reads and output are token counts. Errors count failed tool calls.

| Comparison | Arm | Finished | Code passed | Timeouts | MCP used | Seconds | Steps | Calls | Errors | Input | Cache read | Output |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Original direct | Plain | 12/12 | 12/12 | 0 | 0 | 144.34 | 37 | 25 | 1 | 42,559 | 89,694 | 3,363 |
| Original direct | MCP | 12/12 | 12/12 | 0 | 12 | 117.22 | 38 | 26 | 1 | 34,904 | 73,727 | 2,769 |
| Original optional | Plain | 12/12 | 12/12 | 0 | 0 | 143.79 | 37 | 25 | 1 | 42,553 | 90,860 | 4,567 |
| Original optional | MCP | 12/12 | 12/12 | 0 | 5 | 128.17 | 42 | 30 | 1 | 52,866 | 130,959 | 3,267 |
| Held-out direct | Plain | 12/12 | 12/12 | 0 | 0 | 132.78 | 36 | 24 | 0 | 42,905 | 86,687 | 3,728 |
| Held-out direct | MCP | 12/12 | 12/12 | 0 | 12 | 124.72 | 41 | 29 | 3 | 36,297 | 86,641 | 3,797 |

**[Direct editing on the original tasks](qwen-direct.json).** Compared with the [old direct run](../qwen-direct.json), successful assisted completions rose from 7 to 12, timeouts fell from five to zero and patch errors fell from 242 to one. The remaining failure on HumanEval/66 was followed by a successful patch. Against the new plain control, assisted client time was 18.8% lower, input 18.0% lower and output 17.7% lower. All 12 pairs were faster with direct editing. Median time saved was 2.00 seconds per task. The agent took one more model step overall.

**[Optional tools on the original tasks](qwen-optional.json).** Compared with the [old optional run](../qwen-optional.json), successful assisted completions rose from 10 to 12, timeouts fell from two to zero and patch errors fell from 75 to zero. Against the new control, assisted client time was 10.9% lower and output was 28.5% lower. Input rose 24.2% and the agent took five more steps. Nine pairs were faster with the tools available, with median savings of 0.51 seconds. All five assisted tasks that used MCP included both a native read and MCP inspection. The other seven used native editing alone.

**[Direct editing on held-out tasks](qwen-holdout-direct.json).** Both arms finished 12/12. The MCP arm recovered from three failed patch calls. It used 15.4% fewer input tokens, 1.9% more output tokens and five more steps. Client time was 6.1% lower in aggregate and lower on nine of twelve tasks. Median time saved was 1.00 second. The full comparison including setup and grading took 282.83 seconds. The smaller timing difference and higher output on these tasks argue against extrapolating the original sample's savings.

Both comparisons on the original tasks had identical completion rates within pairs (exact two-sided sign test p = 1). Whole experiments including setup and grading took 291.08 seconds for direct editing and 297.44 seconds for optional tools. We did not time setup separately by arm.

## How to read these numbers

We adapted [OpenAI HumanEval](https://github.com/openai/human-eval/tree/b9453e8f1865df0a0057a1383767caa400acfbcf) for single-file edits in isolated temporary projects. Each trial had a 120-second client timeout, one Python stub and the original editing prompt. The client could neither run commands nor see the reference or tests. Independent Python WASI grading checked the saved file against the original tests. Each sample rejected all 12 unfinished stubs and accepted all 12 reference solutions. Completed passes require both a normal return and passing code. The denominator includes every timeout and failure.

The [runner](../../../../tests/live/humaneval_pilot.py) sorts task IDs by SHA-256 of `sg-v1:` plus the ID, then takes ranks 1 through 12 or 13 through 24. We used seed 20261218 for within-pair order, reversed in direct editing as in the original experiment. Each comparison has fresh plain controls. The direct retest ran first, followed by optional tools and then held-out direct editing. The two original comparisons reuse the same tasks. Do not pool their scores as independent samples.

* **Plain** allowed OpenCode's native read and edit tools.
* **Direct** allowed only MCP inspection and guarded patching on the assisted side. This isolates the editing path.
* **Optional** allowed native tools alongside MCP inspection, task setup, patching and verification. Offering a tool does not guarantee the model uses it.

Seconds sum client runtime including startup and timeouts. The agent's server connection check, project initialization and grading are outside this timer. Timings are local observations with half-second polling. The first comparison overlapped some local compilation and tests. Caching, model sampling and machine load were uncontrolled. Input, cached reads and output are separate OpenCode counters. They should not be interpreted as charges. Differences in step count refer to model steps, not user messages.

These small public tasks have a high baseline pass rate. Results cannot establish improved model intelligence, generalization to private code or resolution of multi-file repository issues. The held-out set is new to this experiment, with unknown model training exposure.

## Reproduce and audit

Use the dependencies and runtime described in the [original pilot](../README.md). Run from the source root. The [audit](../../../../tests/live/audit_qwen.py) reconstructs saved files, verifies digests, recalculates task order, reruns controls and regrades each candidate. It requires no model calls. The first run may download pinned fixtures. The ledger check requires the matching binary in `target/release`.

```sh
python tests/live/test_edit_only.py
python tests/live/test_qwen.py
python tests/live/check_retest.py
python tests/live/qwen_results.py
```

To collect new trials, use fresh output filenames and the same local endpoint. The two controls are [original sample](control.json) and [held-out sample](holdout-control.json).

```sh
python tests/live/humaneval_pilot.py --live --local-qwen --mcp-only --out target/new-direct.json
python tests/live/humaneval_pilot.py --live --local-qwen --out target/new-optional.json
python tests/live/humaneval_pilot.py --live --local-qwen --mcp-only --holdout --out target/new-holdout.json
```

The [Rust suite](rust.json) initially failed one timeout test before a grandchild PID was recorded. After separating startup and requiring a live observation, 110 tests passed. [Three independent release checks](tree.json) each observed both descendants alive and then stopped.

The [automatic client checks](automatic.json) use four reference-assisted repairs and no model. The [eight local validation stages](validation.json) include the real process timeout test and strict repair controls. The [ledger](ledger.json) binds these reports to this candidate. The original release's full platform matrix and source retrieval measurements remain separate.
