# SlopGate

[![CI](https://github.com/pwoodman/slopgate/actions/workflows/ci.yml/badge.svg)](https://github.com/pwoodman/slopgate/actions/workflows/ci.yml)

SlopGate is a local Rust verification gate for coding agents. The CLI and MCP server share an engine. Only the opt-in live benchmark calls a model. See the [implementation status](docs/IMPLEMENTATION_STATUS.md), [prior Qwen measurements](docs/benchmarks/quality/README.md) and [test matrix](tests/matrix/README.md) for the scope actually tested.

For known paths, start with `begin_task` and `read` or inspect the named file directly. Reuse returned source and hashes across edits. A second identical compact inspection returns a reuse notice. Use `full: true` for a fresh copy. Use `repo_map` and symbol discovery when the location or callers are unknown. See [scoped retries](docs/SCOPED_REPAIR.md#automatic-selection-and-coordinated-edits) and [CI and release checks](docs/DELIVERY.md).

## Current release

SlopGate 1.4.0 adds [task change reviews and review history](docs/CHANGE_REVIEW.md) to the CLI and MCP server. Use the [ten-step benchmark](docs/EVOLUTION_BENCHMARK.md) to check whether a solution preserves earlier behavior as requirements grow. The release includes [scoped OpenCode repairs](docs/SCOPED_REPAIR.md) and bounded numeric mutation checks for Python, JavaScript, TypeScript and Go. [RC2 timings](docs/benchmarks/rc2/README.md) describe the earlier Windows candidate.

To see the on-demand specialist tools, start with
`probe {"kind":"specialist","target":"list"}`. The [behavior guide](docs/benchmarks/behavior/README.md)
includes a public knockout example, private verifier setup, budget checks and
the full completion sequence. External behavior contracts are optional. Once
configured, every capability must pass on the final tree.


See [build and packaging](BUILD_STATE.md) and the [review guide](docs/benchmarks/review/README.md)
for caller checks, framework profiles, persistent project summaries, dependency
analysis, failure recovery and measured performance. The [independent acceptance
guide](docs/benchmarks/specialists/README.md) explains how to configure trusted
tests through an external policy. Earlier results are in [build history](BUILD_HISTORY.md).

## Automatic repair context

In a build from this checkout, use `repo_map` with `{"query":"total","subdir":"src"}` to find declarations, including names beyond the file preview. Pass a returned range to `inspect` for source and the edit hash. For a supported function, `probe` with `{"kind":"symbol","target":"src/api.py","symbol":"total","discover":true}` checks likely callers and tests. Explicit `also` files have priority within the three-file limit. See the [navigation examples and measurements](docs/SYMBOL_NAVIGATION.md) and [SlopGate repair skill](.agents/skills/slopgate-repair/SKILL.md). Previously packaged binaries do not include these changes.

See the [API, symbol and health guide](docs/API_SYMBOL_HEALTH.md) for version evidence, caller examples, scoped repair suggestions, optional health thresholds on symbol edits and local MCP configuration review.

After editing an active task, use `probe {"kind":"change_review"}` or
`slopgate --json report --kind change_review` in a build from this checkout.
The [change review](docs/CHANGE_REVIEW.md) ranks changed files, lists direct
consumers and likely tests, and summarizes existing suite evidence. It runs
no project commands and leaves verification and acceptance unchanged.

The report also maps requirements to independent suite receipts, flags
possible data loss and explains its static test scores. Use
`slopgate --json record-review` once per task to opt into
[architecture history and recurring blocker suggestions](docs/CHANGE_REVIEW.md#comparing-tasks).
The [ten-step benchmark](docs/EVOLUTION_BENCHMARK.md) is a separate, explicit workload.

For a focused Python fix in OpenCode 2, see [scoped line repairs](docs/SCOPED_REPAIR.md). Single-function repairs take a line number and replacement statement. The server checks the candidate syntax before saving. A scoped session automatically runs a unique approved Python test suite from a trusted external policy unless discovery is disabled.

Set `stage`, `suggestions` and `stepwise` to `true` in the scoped task to try verified proposals. Small models can submit a displayed edit by ID or skip it and edit manually. Staging tests the proposed changes in disposable copies and requires two complete public passes before writing. See [test before writing](docs/SCOPED_REPAIR.md#test-before-writing) for policy and isolation requirements.

See [API research and troubleshooting](docs/API_TROUBLESHOOTING.md) for OpenAPI lookup, HTTP diagnostics, mapping conversions, terminal states and coordinated Python repairs.

Use `inspect` with `also` for the implementation and its caller or public test. For example,
`{"path":"lib/prices.py","also":["tests/test_prices.py"]}` returns matching imported calls and signatures when visible in the inspected pages. The same links appear through `begin_task` with `read`. This works in text and structured MCP replies. Static Python and relative JavaScript or TypeScript matches are hints. Dynamic dispatch, shadowing, partial pages and re-exports can make them incomplete or inaccurate.

For a compact exploratory view before choosing an edit, use `inspect` with
`{"path":"lib/prices.py","outline":true,"also":["tests/test_prices.py"]}`.
This reads up to three files locally and returns bounded declaration previews, with
individual errors for unavailable related files. Outlines are static, can be
incomplete or truncated, can include code on the same line as a declaration,
and do not explain behavior. Inspect the chosen symbol or
line range separately to obtain exact source and a current edit hash before
`patch_exact`. This is deterministic local analysis; it does not use a worker model.

`run_smart` adds focused advice to supported failure reports. For tests running elsewhere use
`probe` with `{"kind":"diagnose","target":"AssertionError: 'ready' != 'ready.'"}`.
Send only redacted text up to 16 KiB. Reported logs never satisfy a verification gate.
When showing a public `challenge_capability` result, display the returned `observed` fields and `conclusion` directly. A knockout measures one change. It cannot certify overall correctness.

See the [repair evaluation](tests/live/paired/TRANSFER.md) for observed failures and limits.
The [repair and measurement guide](docs/REPAIR_MEASUREMENT.md) covers linked Python
files, automatic contract checks, retry limits and opt-in local counters.

## Start OpenCode without editing settings

On Windows, extract the current Windows archive and double-click **OpenCode.cmd**. Pick a trusted project. OpenCode must already be installed on PATH. The launcher uses built-in PowerShell. It chooses native tools alone for a standalone source file outside Git, repair tools for eligible Python projects with an approved suite, and general MCP tools otherwise. The choice applies only to that session. Canceling the picker exits. The launcher does not install tools, choose a model, or start a paid request. Use the normal client if the project already registers SlopGate.

From a source checkout, build first. On Windows you can then double-click `install/OpenCode.cmd`. For a terminal-only connection check, run `OpenCode.cmd --check` from the chosen project using the launcher's full path. If inline OpenCode settings already exist, the Windows launcher stops and preserves them. The cross-platform alternative `python -I install/opencode.py PROJECT` merges compatible inline settings for one child process. Add `--check` to list connections without running a model.

Override detection with `--general` for normal MCP access, including on standalone files. For an explicit Python repair with an existing command allowlist, use `OpenCode.cmd --repair` or `python -I install/opencode.py PROJECT --repair`. This selects the six repair tools for the session. It keeps native OpenCode tools and existing permissions in place. Both launchers load the duplicate-read filter when registering SlopGate.

The filter keeps one copy of recognized, identical native reads starting at line one and matching SlopGate inspections within a user turn. It retains edit hashes and clears its history when another tool runs, a read fails, or the output cannot be safely recognized. It reduces repeated context, not the cost of issuing a second tool call.

**OpenCode 2** can show a connected server while presenting its tools through Code Mode. The launchers expose SlopGate directly and load a directory plugin with guidance for Plan and Build. For a persistent setup, see [OpenCode 2 configuration and checks](docs/AUTOMATION.md#opencode-2). Tool selection remains voluntary.

## Run locally

On Windows with GNU Rust, use `.\install\build.ps1 -Toolchain GNU -Test`. On a supported native Rust toolchain with a C and C++ compiler use `cargo build --release --locked`. Launch the built executable with `--root PROJECT serve`. Keep the working directory and project root explicit. Use `slopgate --json self-test` for a quick local smoke test. Run `slopgate init` inside a project to create its default policy.

**No tuning required.** Existing registrations use automatic response selection when the updated server starts. By default, OpenCode gets ten common tools and a single text reply. Recognized Codex, Cursor and Claude Code client names get ten tools with structured replies. Unrecognized clients keep the compatibility catalog and both representations. An empty command allowlist automatically hides unavailable test options from general tool discovery. The launcher uses project structure and approved commands for the Python workflow. Detection never executes the suite. See [detection and overrides](docs/CAPABILITIES.md) and [project detection and safeguards](docs/AUTOMATION.md).

For a new registration, a generic client entry only needs the executable and project paths.

```json
{
  "mcpServers": {
    "slopgate": {
      "command": "D:/tools/slopgate.exe",
      "args": ["--root", "D:/work/example", "serve"]
    }
  }
}
```

OpenCode uses its own configuration shape. Use `install-hook --host opencode` from the intended project to register the executable voluntarily. For a private install, the Windows installer accepts `-Destination`, `-Project`, `-HostName`, `-NoPath` and `-DryRun`. It preserves backups and refuses to terminate an active client. Back up project changes before upgrading.

If OpenCode rejects `tools/list` because `ttlMs` or `cacheScope` is missing, check the executable named in `mcp.servers.slopgate.command` (v2) or `mcp.slopgate.command` (v1). An absolute path can keep launching an older copy after a rebuild. Point the entry at the updated server and reconnect SlopGate. Each catalog page includes `"ttlMs": 0` and `"cacheScope": "private"` so the client can refresh tools when the session changes.

After building, run `python tests/validate.py --quick --out target/quick-check` for the executable, protocol checks and exploratory edit handoff. Omit `--quick` to include installation, process-tree cleanup, independent grading, negative controls and both repair workflows. Use a fresh directory each time. Each stage prints one line and saves detailed logs. See [extended validation](tests/matrix/README.md) for native, database and performance checks.

For local packaging, use Python 3.12 or newer. `python install/bundle.py --behavior` packages the Windows behavior candidate against its own evidence ledger. `python install/source_bundle.py` packages reviewed source, tests and reports. The source snapshot excludes dependencies, compiled outputs and cached repository data. Both commands create checksummed private archives under `dist`. Review individual dependency obligations and signing before redistribution. The container recipe uses a limited build context and a non-root runtime with Git and Python. Hosted container verification remains pending.

## Short verification loop

1. Call `begin_task` with requirements, acceptance and scope before editing. Include production and test files. Set `read` to up to three paths to get source and expected hashes. Specify exact `required_suites` when the task needs more than one runner or selection.
2. Add a regression with `patch_exact`. Pass the returned `expected_hash`, one unique search span, explicit `replace` and a test argv array in `run`. Confirm the targeted assertion fails on the original behavior. A tool error or failing import is insufficient. Reuse `after_hash` after successful edits.
3. Repair the implementation with `patch_exact` using the original source hash. Set `run` to the same suite, `verify` to true and `finish` to true. Confirm the final acceptance receipt. Check individual stages before retrying. A failed follow-up test leaves the successful edit in place.

### Repairing a failed Python call

When the task scope names one Python source file and one Python test file, the first matching failure from `run_smart` can suggest likely methods automatically. The hint also appears on a test run attached to an edit. A name match is a lead. Check the caller and implementation before editing.

For external tests, call `probe` with `kind="repair"`, `target="api.py"`, `caller="tests/test_api.py"` and `sample` containing up to 16 KiB of redacted public Python traceback text. The probe reads only those two files. Each candidate has a ranking reason. Implementation frames and calls at the failing assertion take priority, followed by methods that write shared state, local helpers and other calls in the test. Receiver types and call order are inferred from source and can be ambiguous.

The default response prioritizes the failure and a nearby public check. Use `full=true` to expand the bounded report to at most three caller excerpts, five ranked definitions, eight local dependency records and twelve contracts. Both views return the source hash. Contract rows identify the caller, line and relevant symbols, including checks for exception arguments and state after failure. Only an explicit, unambiguous verbose unittest success in the supplied sample gets `reported_pass=true`. All external results remain advisory.

To preview a proposed function without editing files or executing code, supply both `symbol` and `replacement` on the repair probe. The traceback is optional for a preview. For example, this request compares a proposed constant return against the current implementation and public callers.

```json
{
  "kind": "repair",
  "target": "api.py",
  "caller": "tests/test_api.py",
  "symbol": "Price.total",
  "replacement": "def total(x):\n    return 1"
}
```

Review `regression_risks` for changes to validation, boundaries, exception types or arguments, normalization, writes and returns. A `recheck` points to a relevant public case when available. The preview compares a single definition with the current file. Symbol patches also report static risks for edited definitions across the batch. Warnings never block edits or change verification. Absence of a warning gives no assurance of correctness.

To avoid a whole-file rewrite, pass `symbol="Cart.total"` or a module function name to `patch_exact` alongside `path`, `expected_hash` and `replace`. Add up to eleven objects with the same fields in `also` to edit related definitions in one transaction. Same-file edits share the original hash. Cross-file batches require an active task that includes the edited files. Supply complete unindented definitions with their exact original signatures. SlopGate preserves existing decorators and also accepts their exact original prefix. It checks the combined parse, function boundaries, scope and hashes before writing. Use normal exact search for ambiguous definitions, multiline literals in methods or signature changes. An `unresolved_local_calls` warning points to calls that may rely on inheritance or dynamic binding.

Add `evaluate=true` and a unittest or pytest argv in `run` to evaluate symbol edits in disposable copies of the indexed project. This requires an active task and a complete failing baseline. SlopGate retains the candidate when the same tests run, at least one failure clears and no test gains a failure or runtime error. Incomplete or changed test identities and skips block retention. The `evaluation` report includes the fixed and regressed cases and references both logs. Add `verify=true` to run the final suite and gate on the retained working tree. The evaluation itself creates diagnostic evidence only.

In the same session, `newly_failing` lists up to three previously passing tests that now fail assertions. It compares complete results from the same task, command, environment, runner and test identities. Missing data, errors and skips prevent comparison. The warning does not automatically undo an edit or change acceptance.

For two-file Python repairs, `SLOPGATE_PROFILE=repair` gives a shorter schema. Use `begin_task` with `goal`, `acceptance`, `source`, `tests` and `argv`. Supply the same `argv` on each `patch_exact`, adding `finish=true` only for the final edit. The profile opts into strict regression replay. Both files must exist. See [workflow controls](tests/live/workflow_controls.py).

The separate tools remain available. `inspect` supports related reads via `also`, ranges, symbols and hashed continuation. `run_smart` supports `verify=true` and optional `finish=true`. For an explicit final step, call `finish_task` after a full passing verification. Use `read_log` only for missing details. `trace` returns a next action. A scope override on `verify_slop` yields a partial receipt.

## What a PASS establishes

The gate checks for changed code, rule findings, selected runner evidence and freshness. Ordinary code changes require positive execution under the default policy. Single runs cover only their actual selection. A narrower pass cannot clear a different failed command. Use [component policies](docs/POLICY.md) for mixed repositories. Indexed content, test identities where available, command output, environment and policy are checked again at acceptance. Documentation-only work can have no test run. Ignored, binary, generated or oversized inputs have limited coverage.

`strict_repair=true` supports [specific Python, Node, Go, Cargo and Java suites](docs/AUTOMATION.md#regression-replay). Edited regressions must fail by assertion twice on temporary copies of the original code and pass on the repair. Supported Python changes also receive selected mutation checks. A zero mutation count means none were exercised. Surviving or equivalent mutants require review. No local gate can prove bug freedom or defeat hostile same-user code. Read [capabilities](docs/CAPABILITIES.md) and the [threat model](docs/THREAT_MODEL.md) before enabling commands.

## Test a model on repair tickets

Use the [paired benchmark](tests/live/README.md) to compare OpenCode with and without MCP. The older `benchmark --compare` harness supplies a reference edit to one arm. It cannot establish a model advantage.

```text
cargo build --release --locked
python tests/live/test_benchmark.py
python tests/live/bench.py --out target/controls.json
python tests/live/bench.py --live --model opencode/iceman-free --out target/live.json
python tests/live/report.py target/live.json
```

The first benchmark command is offline. Only `--live` invokes a remote model. Live runs execute generated code on the host. Use a disposable environment with no sensitive files or credentials. See the [current evidence](docs/benchmarks/implementation/README.md), [historical paired rerun](docs/benchmarks/rerun/README.md) and [earlier measurements](docs/benchmarks/RESULTS.md).

## Reproduce response measurements

```text
cargo build --release --locked
python tests/measure_mcp.py target/release/slopgate.exe
```

Pass multiple executable paths to compare builds. The script checks the returned source and Python version before reporting response bytes and median elapsed time for five calls after one warmup. It does not measure provider tokens or model turns.

CLI exit codes are 0 PASS, 1 FAIL, 2 UNVERIFIED and 3 INTERNAL.
