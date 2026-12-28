# Assisted quality trial

Use the release executable, OpenCode CLI, Git, Python and the local Qwen endpoint listed below. Run in a disposable environment. The trial and regrade execute generated code under the current account. Offline audit checks consistency without running submissions.

```text
python tests/live/quality_trial.py --live --report quality-new.json
python tests/live/quality_trial.py --audit --report quality-new.json
python tests/live/quality_trial.py --regrade --report quality-new.json
python tests/live/quality_boundaries.py --report quality-new.json --out extra-new.json
```

The order is fixed before calibration. The trial uses the same tickets, native permissions, time budget, prompts, models and grader as the assisted side of the automatic workflow comparison. Strict acceptance additionally requires a local receipt. The report separates this from independent strict success. All attempts remain in the primary result. If a separate follow-up is needed, give it a new filename.

# Automatic workflow trial

The launcher and plain arms retain identical native permissions. The launcher adds its selected profile and the six permitted repair tools in the repair fixtures. Work in a disposable environment with trusted inputs. The repair runner and regrader execute generated Python with account privileges. The HumanEval runner uses Wasmtime. See [measurements](../../docs/benchmarks/routing/README.md).

```text
python tests/live/test_routing.py
python tests/live/route_controls.py --out quality-controls.json
python tests/live/route_trial.py --live --out new-route.json
python tests/live/audit_repairs.py --routed --report new-route.json --regrade
python tests/live/repair_results.py --routed --report new-route.json --out new-sensitivity.json
python tests/live/webhook_extension.py --routed --report new-route.json --out new-extension.json
python tests/live/route_humaneval.py --live --report standalone.json
python tests/live/route_humaneval.py --audit --report standalone.json
```

The published comparison used the original launcher repair plugin retained as `install/repair-base.mjs`. The current launcher adds a repeated-failure warning. To audit the trial, provide the measured executable to `audit_repairs.py --routed --ledger --binary TRIAL_EXE` with the executable measured on repairs. The standalone study used the follow-up binary. To check that release use `route_humaneval.py --audit --report docs/benchmarks/routing/standalone.json`, `route_controls.py --intervals docs/benchmarks/routing/paired.json --out new-checks.json` and `route_followup.py --regrade --report docs/benchmarks/routing/followup.json` from this directory's script paths. Add `--ticket retry_after` and specify `retry.json` for the other follow-up. Only replay saved submissions that you trust.

The automatic repair trial uses the same tasks, prompts, independent grader, order and timeout as the earlier dedicated profile. The extra index check is separate from the original score. The standalone test compares the original plain client with the automatic native route and verifies identical client configuration hashes. A single standalone file has no registered MCP tools in this mode. Only commands marked --live request the model.

# Paired repair benchmark

Run from the checkout root after building the release binary. Use a disposable development environment. Native model-generated Python and saved test code can run with your account permissions. Temporary directories isolate projects but do not sandbox execution.

```text
python tests/live/repair_benchmark.py --out calibration.json
python tests/live/repair_benchmark.py --live --out new-trial.json
python tests/live/audit_repairs.py --report new-trial.json --regrade
python tests/live/repair_results.py --report new-trial.json --out sensitivity.json
python tests/live/webhook_extension.py --report new-trial.json --out extra-schema.json
python tests/live/test_repairs.py
node --test tests/compact_reads.mjs
```

Use fresh filenames. Live collection requires OpenCode, Git, Python on PATH and local qwen4-35b-a3b at http://127.0.0.1:8000/v1. Regrading executes saved code. For a read-only check against the exact published executable use `python tests/live/audit_repairs.py --ledger`. The [report](../../docs/benchmarks/repairs/README.md) explains the controls and score.

# Original repair benchmark

Run from the repository root with Python 3.11+, Git, and the release executable built with `cargo build --release --locked`. The runner needs `python` on PATH. Local controls and grader tests run in CI. OpenCode calls are opt-in.

```text
python tests/live/test_benchmark.py
python tests/live/bench.py --out target/controls.json
python tests/live/bench.py --live --model opencode/iceman-free --out target/live.json
python tests/live/report.py target/live.json
```

Choose a listed free model with `opencode models opencode`. Set `--case pagination` to select one ticket, `--arm mcp` or `--arm plain` for a single arm, or `--repeat 3` to collect more pairs. Both arms run by default. The runner shuffles order within each trial with a recorded seed. Default seed 8675309. A trial uses a new CLI process and temporary Git checkout per arm. The default timeout is 300 seconds per attempt. Use a fresh output filename each time. Add --include-diff to keep small text diffs of the allowed files for human review. Raw CLI logs and model reasoning are excluded from the report. Exit codes are 0 for success, 1 for a completed quality failure and 2 for incomplete evidence or a configuration error. The runner stops on a reported free limit.

| Ticket | Real behavior under test | Faults seeded individually |
| --- | --- | --- |
| pagination | Stable order exports with identical timestamps, missing cursors and page limits | Inclusive cursor, ID-only filtering |
| billing | Signed refunds, decimal ties, large values and malformed inputs | Truncation, rounding biased toward positive values |
| webhooks | SQLite replay across connections, per-tenant uniqueness, constraints and rollback | Suppressed constraint errors, overwrite on duplicate |
| cache | Separate adapter, tenant isolation, normalized keys, TTL and mutation of returned lists | Shared tenant keys, late expiration, mutable result alias |

## Evidence

Both arms get the same service ticket, starter source, public tests, regression file and unrelated uncommitted edit. In the original coached comparison, the MCP arm gets extra tool instructions and the local SlopGate release. The model receives no fixture solution, hidden tests or mutant source. This measures the entire workflow including its prompt and tool overhead.

The independent grader copies the submitted code into fresh directories. It runs original public checks, hidden behavior checks and the submitted tests separately. It also replays the submitted tests against a known-good implementation, the starter and individual defective variants. A strict pass requires all of the following.

- Only the designated module and regression file changed. The dirty README must survive.
- The public and hidden checks pass. Submitted tests pass on both the candidate and the known-good version.
- Submitted tests produce an assertion failure on the original and every seeded fault. An exception, import error, timeout, skipped test or empty suite earns no detection credit.
- In the MCP arm, OpenCode completed the required MCP operations and the harness could revalidate acceptance after the final edit.

Offline calibration exercises the real stdio server and checks that each hidden suite rejects its broken starter and mutants. It also submits empty, skipped, always-failing, literal-true and disconnected tests. `gate_on_bad_tests` records the actual gate results. Both the gate and the independent grader must now reject all five. A separate regression check ensures that passing duplicate-only tests cannot authorize broad SQLite constraint suppression. A control PASS is evidence for the grader, not a model score.

## Interpretation

Use `report.py` for matched pairs only. Failed quality checks stay in totals. Incomplete or unmatched pairs are listed separately. Inspect individual checks in the raw JSON to distinguish incorrect implementations from weak tests. Lower time or token totals with lower quality can mean the model stopped early.

Elapsed time includes OpenCode startup and provider delays, excluding independent grading. Steps are OpenCode step-finish events. Tool bytes count the UTF-8 output strings reported by OpenCode. Tokens are summed separately by the categories returned by the CLI. Cache reads and reasoning may be accounted for differently by different providers. Missing counters remain unknown. No conversion from characters or estimate of money saved is used.

These are small synthetic Python services. They do not represent a large production repository, every language, hostile test code or extended maintenance. One trial cannot establish a reliable general speedup. Run repeated pairs and review per-ticket differences. The CLI filters tools and uses temporary directories, but generated code runs as the local user. Use an isolated machine or disposable VM without secrets. OpenCode can retain local sessions.


## Untuned comparison

Run `python tests/live/bench.py --automatic --fresh --out target/new-controls.json` to calibrate the independent retry and query tickets locally. The controls have hidden assertions, two mutations per case and misleading test submissions. These are synthetic cases and no provider participates in calibration.

For an authorized free-provider run, add `--live --repeat 3` with a fresh output path. Both arms receive the same prompt and baseline client permissions. Only the MCP arm gets access to the seven permitted server tools. All presentation switches are removed. The MCP arm may use combined calls but still needs a fresh, independently rechecked acceptance. Use `--previous PATH` for a third arm. Run `python tests/live/report.py PATH` to reject mismatched prompts and compare complete attempts. The report accounts for incomplete attempts separately. Keep the source files, prompt hashes, model and installation fixed across runs.

## Automatic client selection

Run `python tests/live/automatic.py --out target/automatic.json` after a release build. Nine stdio cases cover identity selection, missing and unfamiliar names, override settings, compact cursor bounds, full replies, rejected writes, a fresh handshake and per-request client hints. Four fixed repairs use a simulated OpenCode handshake without presentation switches. Each requires a red assertion, green execution, ledger-matched acceptance and independent grading. This is an offline test. It does not consume a provider quota.

## Additional comparisons

- Add `--previous PATH --repeat 3` to `--live` for a three-arm comparison with a frozen executable. The report separates complete groups from all-attempt costs. Keep incomplete groups for audit. Review tools, token counters, timeouts and strict success together.
- Use `--live --arm workflow --repair-profile` to compare the shorter Python repair profile with plain OpenCode. Grouping has its own prompt and requires a separate report. The local controller never automatically changes model or switches to paid capacity.
- Run `python tests/live/workflow_controls.py --repair-profile --out target/repair-control.json` for fixed reference edits. The harness checks the red assertion, two independent reproductions, green verification and accepted evidence.
- Run `python tests/live/protocol_cost.py --previous OLD --binary NEW --repeat 3 --out target/client-comparison.json` to replay identical accepted repairs using separate calls, batches and text-only variants. Measures discovery, request, response and text byte counts on a persistent server. Timing includes server startup through acceptance. Independent grading comes afterwards. No model tokens are inferred.
- For a separate field-count comparison, install `tiktoken==0.12.0` in an isolated Python environment and run `python tests/live/protocol_cost.py --count-tokens --previous OLD --binary NEW --out target/token-fields.json`. The first use may download the two encoding vocabularies. This records one pass through all 24 combinations by default. It counts the compact JSON tool array once per repair, tool argument objects once per call, rendered text blocks and structured objects separately. Only the counts are saved. Actual clients can transform schemas, drop fields, cache context or resubmit history. Neither encoding is attributed to the free provider. Keep these counts separate from provider usage.
- Use `tests/live/replay.py` only on human-reviewed synthetic diffs in a disposable environment. Replayed submissions are development controls. Replaying known attempts cannot replace a held-out trial.
- `tests/live/corpus.py` validates a pinned [SWE-bench Multilingual](https://huggingface.co/datasets/SWE-bench/SWE-bench_Multilingual) catalog, reserving entire repositories. Install DuckDB in the runner. Use `--fetch-files --controls --out target/corpus-local.json` to cache the selected development source files and test guarded edits. With a populated cache omit `--fetch-files`. The harness never executes downloaded source or uses these controls to claim ticket resolution.

### Independent Git and parser checks on real files

With the development snapshots already cached, run `python tests/live/source_parity.py --corpus target/corpus-local.json --out target/source-parity.json` using the same executable and Python environment. The harness checks every development ticket and excludes the holdout. It verifies cached file digests against the prior edit controls. For the first eligible file in each ticket, it applies all supported text hunks in reverse order through guarded MCP edits and compares the resulting bytes with a separate Git application of the file diff. Git receives a fixed temporary filename and validated text hunks. Original patch paths and metadata stay out of the Git invocation.

The parser separately inspects the untouched file, the Git-matched version and a copy with deliberately invalid tokens inserted on line one. A combined PASS requires both ordinary parses and a line-one diagnostic on the corrupted copy. Unresolved syntax or unsupported file selection is UNVERIFIED. A mismatch against Git or a clean parse of the corrupted control after a clean edit fails the check. Exit 2 means one or more checks remained unverified or arguments were invalid. Read the completed report for details. No downloaded code runs. Git parity covers the selected file only, and a grammar check cannot establish compilation or logical correctness.

See [published runs](../../docs/benchmarks/implementation/README.md). Published reports omit solution diffs. The ledger records hashes of the tested binary and artifacts.
