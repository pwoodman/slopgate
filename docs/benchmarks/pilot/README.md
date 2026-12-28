# Does SlopGate help an AI coding agent?

This page preserves the original experiment. See the [command-aware retest](retest/README.md) for the newer build, including a separate held-out sample.

18 December 2026 · OpenCode 1.19.6 · Windows x64 · [tested release](../implementation/ledger.json)

**On 12 HumanEval tasks, local Qwen wrote correct code for all 12 with or without optional SlopGate tools. It finished 10 with SlopGate available and 12 without.** Both MCP timeouts left correct answers on disk. The sample is too small and too easy to establish a general accuracy effect.

## Qwen 4 results

OpenCode 1.19.6 used the model ID `qwen4-35b-a3b` served at `http://127.0.0.1:8000/v1`. No model weights were downloaded. The endpoint controls its own sampling, caching and quantization. The runner checked the connection to the MCP server before each assisted trial. Timings below sum OpenCode client runs, including startup and timeouts. Preparation, connection preflight and independent grading are outside those times.

**Finished** means the agent returned normally within 120 seconds and its file passed the original tests. **Code passed** includes every saved file, even after a timeout. **MCP used** counts attempts with at least one completed SlopGate call. Errors count failed tool calls.

| Experiment | Arm | Finished | Code passed | Timeouts | MCP used | Seconds | Steps | Calls | Errors | Input | Cache read | Output |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Optional | Plain | 12/12 | 12/12 | 0 | 0 | 151.32 | 37 | 25 | 1 | 42,561 | 90,315 | 4,013 |
| Optional | MCP | 10/12 | 12/12 | 2 | 4 | 360.16 | 165 | 155 | 94 | 60,729 | 1,684,824 | 29,630 |
| Direct | Plain | 12/12 | 12/12 | 0 | 0 | 155.83 | 37 | 25 | 1 | 42,555 | 90,463 | 4,158 |
| Direct | MCP | 7/12 | 7/12 | 5 | 12 | 714.84 | 275 | 268 | 243 | 47,401 | 2,720,095 | 86,086 |

**[Optional tools](qwen-optional.json).** Both arms could use OpenCode's built-in read and edit tools. The MCP arm also had inspection, task setup, guarded patching and static verification. Qwen used at least one MCP operation on four tasks. All 12 assisted tasks included a successful native edit. None recorded a successful MCP patch. This measures offering SlopGate alongside existing tools. Restricting the comparison to the four uses would introduce selection bias.

On HumanEval/159, 69 attempted MCP patches failed after the native edit. The final file was byte-identical to the plain answer. On HumanEval/146, Qwen invoked the verifier 22 times and recorded 18 native edit errors. Both timed out. Across all assigned pairs, the completion difference was -16.7 percentage points with two discordant pairs (exact two-sided sign test p = 0.50). All ten pairs that finished on both sides passed on both sides. Restricting timing to those ten pairs would hide the two most expensive attempts.

**[Direct editing](qwen-direct.json).** Because Qwen skipped SlopGate on eight tasks, we repeated the same 12 tasks with a fresh plain control and reversed run order within each pair. In a separate four-tool smoke test with native edits disabled, the verifier requested a regression test outside the single-file exercise and the agent timed out. We therefore exposed only `sg_inspect` and `sg_patch_exact` in the assisted arm. That configuration passed the smoke test. This exploratory comparison measures editing alone. The two experiments reuse tasks and should be reported separately.

Qwen completed seven guarded edits. The other five attempts (HumanEval/76, 62, 106, 146 and 128) recorded 33 to 55 patch errors each, with no successful edit before timeout. Across the 12 pairs, completion fell by 41.7 percentage points (exact two-sided sign test p = 0.0625). All seven pairs that finished on both sides passed. The five timeouts accounted for 224 of 242 patch errors. The traces establish repeated failures but cannot identify every cause.

**Next engineering priority.** Keep native editing available. Detect repeated unsuccessful patches, give the agent a concise recovery action for stale hashes or invalid ranges, and avoid requesting tests the workspace cannot support. Check the changes against new held-out tasks before claiming a gain.

The JSON `summary.arms` and `summary.paired_delta_pp` fields cover pairs where both agents returned normally. The table and sign tests above use every assigned attempt from `rows`, including timeouts. The two benchmark runs took 539.08 and 900.89 seconds including setup and grading.

Input, cache reads and output are separate OpenCode step counters. Cumulative cached tokens can include repeated context. Killed processes may lack their last step counters. These are local observations, with no provider invoice. The test cannot establish performance on larger repositories or general reasoning ability.

**Setup and exclusions.** An [initial setup attempt](qwen-permission-stop.json) denied the plain arm three reads. We stopped that configuration during the next trial and retained the partial log. After correcting workspace read permissions for both arms, both passed a separate doubling-function smoke test. All 12 pairs then started fresh. The earlier free-provider failure remains separate.

## SWE-bench Multilingual · cost of retrieving known code

We used [SWE-bench Multilingual at a pinned revision](https://huggingface.co/datasets/SWE-bench/SWE-bench_Multilingual/tree/846e647b9f33c0b51b739d005d13d85493c9af09). Of 300 issues, 84 were held out by repository. Of the remaining 216, two lacked an eligible source file. We measured one selected file per eligible issue, covering all 435 reference patch hunks in those 214 files.

| Retrieval strategy | Local o200k_base tokens | What was counted |
| --- | ---: | --- |
| Full file | 1,886,618 | Each selected file once, without tool overhead |
| Targeted SlopGate reads | 347,892 | Arguments and rendered text for every requested hunk, plus a full-file cost on any failed exact-read check |
| Raw line ranges | 34,420 | Required original lines alone, without paths, hashes, tool overhead or fallback |

**Targeted reads cost 81.6% less than full-file reads in aggregate.** They were smaller for 191 of 214 files. The median per-file reduction was 92.8%. All requested spans matched without truncation or redaction in 194 files. For the other 20, the accounting charged the attempted reads plus a full file. This is an accounting penalty. It never sends unredacted source to a model.

The reference patches supplied the locations. A real agent must find them and may need surrounding context. A client that already retrieves exact ranges may use fewer tokens than SlopGate. These totals exclude tool definitions, structured duplicates, prompts, history, model output and caching. The harness used a short synthetic filename with the original extension. It made no model calls and measured no upstream issue resolutions. [Per-file results](context.json) · [Measurement code](../../../tests/live/context_cost.py)

A separate [edit control](../implementation/source-parity.json) checked that 435 guarded edits across those files produced the same bytes as Git applying the supplied patches. The harness already knew the edits.

## HumanEval · paired editing pilot

The comparison uses the [OpenAI HumanEval dataset](https://github.com/openai/human-eval/tree/b9453e8f1865df0a0057a1383767caa400acfbcf). The harness selects 12 tasks by sorting the SHA-256 of `sg-v1:` followed by the task ID. It randomizes the order of the two arms per task with seed 20261218. This is an adapted single-file editing experiment. A full HumanEval leaderboard result would require a different evaluation.

### Original free-provider attempt

| Check | Result |
| --- | --- |
| Original reference implementations passed the original tests | 12/12 |
| Unfinished functions rejected | 12/12 |
| Live attempts using `opencode/iceman-free` | 1 of 24 planned |
| Completed model pairs | 0 of 12 |
| Accuracy change, provider token savings, time savings | Unavailable |

[Grader calibration](control.json) · [Preserved quota failure](free-attempt.json) · [Paired runner](../../../tests/live/humaneval_pilot.py)

In the optional configuration, both arms start with the same function stub, prompt, model and 120-second allowance. Plain OpenCode can read and edit the file. The other arm also has optional SlopGate inspection, task setup, guarded edits and static verification. Both arms lack shell and test execution. Hidden tests run afterward in fresh Python WebAssembly instances with memory and instruction limits, no mounted project directories and no inherited environment. Controls establish that the selected reference solutions work in this runtime. WebAssembly can differ from native Python. This design cannot establish the value of SlopGate's full test and repair workflow.

A completed pair requires two completed client runs. A completed run with a wrong answer counts as a failure. Provider errors, missing attempts and timeouts remain visible separately. Keep pairs where MCP was offered but unused. Report actual use alongside outcome. The paired difference in percentage points is 100 times MCP-only wins minus plain-only wins, divided by completed pairs. The runner also reports the exact two-sided paired sign test. Twelve tasks are a pilot and cannot support broad claims about model capability.

## Regrade or rerun locally

The public reports include a hash and a compact edit for each answer. The audit reconstructs the saved file from the pinned public stub, verifies its hash, and runs it only inside a fresh WASI instance. The local Qwen runner records each answer under the report's adjacent .candidates directory for future regrading. Published reports omit raw provider logs. Recorded errors include the operation and a coarse error category. They do not always identify the cause.

From a source checkout with the dependencies below, these commands read the published reports. They need no model connection.

```sh
python tests/live/audit_qwen.py
python tests/live/audit_qwen.py --direct
python tests/live/test_qwen.py
python tests/live/qwen_results.py
```

To run new trials against the same local endpoint, use fresh output paths and the release binary. The script checks the model ID and limits the client to the loopback provider. The second command runs a separate experiment. Both share a deterministic selection and the same user prompt.

```sh
python tests/live/humaneval_pilot.py --live --local-qwen --out target/qwen-new.json
python tests/live/humaneval_pilot.py --live --local-qwen --mcp-only --out target/direct-new.json
```

Each report records the harness digest used during collection. The optional run predates the addition of the editing-only switch. Its tool selection corresponds to the default local mode.

## Reproduce within a two-hour budget

Use the release executable matching the original ledger. The example uses a saved copy of that executable for ledger verification. Substitute your path to the original binary. The scripts expect it under `target/release`. Run the following from the source checkout in a disposable environment with Git, Python 3.12 and OpenCode for live trials. Use fresh output names. The first run fetches public fixtures and the checksummed [Python WASI runtime](https://github.com/vmware-archive/webassembly-language-runtimes/releases/tag/python%2F3.12.0%2B20231211-040d5a6).

```sh
python -m pip install wasmtime==51.0.0 duckdb==2.0.1 tiktoken==0.12.0
python tests/verify_evidence.py --binary target/he/baseline-d866368c.exe
python tests/live/check_pilot.py
python tests/live/humaneval_pilot.py --out target/grader-new.json
python tests/live/corpus.py --controls --fetch-files --out target/corpus-new.json
python tests/live/context_cost.py --out target/context-new.json
```

For the separate cloud experiment, with explicit authorization and free quota, use the following command. Only the task stub and editing prompt belong in the agent workspace. Original tests and reference solutions remain outside it.

```sh
python tests/live/humaneval_pilot.py --live --out target/paired-new.json
```

Reserve 15 minutes for setup, 60 minutes for the 24 attempts and 15 minutes for checks and reporting. Allow the remaining 30 minutes for downloads and startup. The attempt timeouts total 48 minutes before overhead. Provider availability and completion time cannot be guaranteed. The pilot stops on provider errors. Report an incomplete run as incomplete.

## Earlier live evidence

[Older internal OpenCode comparisons](../implementation/README.md#live-opencode-experiments-on-earlier-builds) were mixed. One MCP build passed 7 of 7 matched attempts against 6 of 7 plain, while another passed 2 of 3 against 3 of 3 plain. Both MCP groups used more reported input tokens. These were internal tickets, earlier builds and incomplete runs. They do not establish a current model advantage.
