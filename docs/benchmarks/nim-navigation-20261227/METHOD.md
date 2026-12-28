# NVIDIA NIM benchmark method

This run compares native file tools with SlopGate on the same 12 synthetic Python repair tasks under several workflows. The 35 pairs reuse tasks. Each workflow has its own native control and one scored attempt per side per task. The controls share no live conversation or edits. Scores measure this hosted model and workflow, with no estimate of run-to-run variance.

## Execution

The requested NVIDIA model was `nvidia/nemotron-3.5-super-vl-120b-a12b`. Tool-call calibration returned `private/nvidia/nemotron-3.5-super-120b-a12b`. The runner used the NVIDIA developer API and disabled thinking. The scoped runs used OpenCode 2.6.6, a local forwarding proxy bound to that model and temporary project and profile directories. No other model was selected.

The Windows x64 SlopGate executable had SHA-256 `37bbddc0ff5fccf85850b78bef62edd3e54dea4f07c01bf256185adc1d36cce1`. Runs overlapped on the same host and provider. Timings include provider latency, queueing and any in-request retries. Direct runs include grading, while OpenCode durations measure the client process and exclude final grading. Compare times only within a workflow.

## Direct API comparisons

The two 12-pair runs used the same starter modules, public test files and contracts. Each source had 160 extra helper functions. The harness alternated which arm went first. Both arms had a bounded file reader and exact text replacement. The assisted side also had SlopGate inspection and guarded editing. No model could run tests directly. Each attempt had up to eight requests with temperature zero and up to 1,600 output tokens per request. The final file was graded even when the last request used the remaining budget.

- **Outline** supplied the MCP arm with a multi-file declaration preview before its first request.
- **Navigation** replaced that preview with ranges, signatures, calls and possible callers. The harness counted public call names and searched up to 12 candidates by frequency. It used `repo_map` and a symbol probe with `discover=true` for up to two unique matches, resolving class names from the starter syntax. Selection used no answer keys, hidden tests or prior grades. This is an automatic routing experiment. It does not test voluntary choice of the new tools or execution of the project skill.

The task names the source and test file. These small fixtures do not measure search in an unfamiliar large repository. A shorter initial message can still lead to more total input if the model takes more turns.

## OpenCode comparisons

The five stateful cases and six coordinated cases ran through actual OpenCode in standalone mode. Both arms could read fixture files and edit only the source. The scoped MCP workflow included suggestions, guarded edits and public test feedback through the project plugin. Generated Python ran in the existing WASI guest. The native workflow had no staged public-test bridge. No general shell was available to the model.

Stateful scoring used three public and 12 reserved checks per case. Coordinated scoring included the full public and reserved tests, including contract checks outside the public staging bridge. A rejected candidate that leaves the starting file unchanged scores as a failed repair even if rejecting it protected the user's working tree.

## Evidence and replay

A pass requires a saved change, unchanged protected inputs, preserved structure under the existing grader, plus both public and reserved suites passing. A provider interruption is unscored. Completed quality failures stay in the score. Separate reports record tool selection, automatic calls, final source hashes, test counts, and input and output usage. Direct usage comes from the NVIDIA API. OpenCode input totals include cache reads as reported by the client. Token counts include repeated conversation history and exclude calibration. They do not establish a monetary charge.

The [audit script](../../../tests/live/paired/nim_audit.py) checks executable identity, matching paired inputs, tool traces and grades. It reconstructs direct submissions from edits and reads the saved OpenCode candidates. It re-executes both suites under the fuel and memory limits of the WASI guest. Local traces can contain generated code and machine paths, so the published JSON includes metrics and hashes only.

## Interruptions and sensitivity

Both direct runs produced a transport error on one assisted attempt. The outline run lost `sample_window` after five recorded responses and the navigation run lost `pair_meter` after one. The repeat passed for `sample_window` and failed for `pair_meter`. Scoring the interrupted attempts as failures would yield 6/12 for outline and 7/12 for navigation. The interrupted calls added at least 18,528 and 1,347 recorded tokens respectively, outside the completed-attempt totals.

The initial coordinated OpenCode calibration failed before any task. The next calibration succeeded. OpenCode then returned an empty response on the assisted `table_bookings` task after eight turns with no saved edit. A fresh attempt passed. Count this as a failure for a conservative first-attempt comparison. The client did work before the interruption, including 958 output tokens. This sensitivity matters when deciding whether assistance improved quality.

The original reports and traces remain in the local run directories. Completed attempts were copied forward unchanged. Neither passing nor failing graded attempts were replaced. The retained direct results include two attempts per workflow at the eight-request limit, both on `pair_meter`. The navigation-assisted candidate passed the public tests and failed a reserved assertion before exhausting the guest fuel budget. No incomplete test suite received pass credit.

## Reproduction

Use the existing prepared WASI fixture cache, OpenCode client, SlopGate release build and NVIDIA developer credential. The live commands below send synthetic tasks to NVIDIA. Use fresh output names. Run from the repository root.

```powershell
python tests/live/paired/exploration_trial.py --outline --out target/new-outline
python tests/live/paired/exploration_trial.py --navigation --out target/new-navigation
python tests/live/paired/nvidia_trial.py --group new-interactions
python tests/live/paired/nvidia_scoped_holdout.py --out target/new-scoped
```

For a direct run with all rows present and provider interruptions, repeat the same command with a new output directory and `--retry-incomplete OLD_DIRECTORY`. The harness copies completed attempts and retains interrupted rows in the new manifest. Use the same navigation flag and executable.

For interrupted coordinated OpenCode runs, use `--resume-from OLD_DIRECTORY` with a new output path. The runner checks build, plugin, fixture and model identity, carries the recorded scores forward and runs unfinished attempts.

The offline commands below require the original run directories, including traces. They do not contact a hosted model.

```powershell
python tests/live/paired/nim_audit.py outline target/new-outline --out target/outline-audit.json
python tests/live/paired/nim_audit.py navigation target/new-navigation --out target/navigation-audit.json
python tests/live/paired/nim_audit.py interactions target/repair-20261223-2344/new-interactions --out target/interactions-audit.json
python tests/live/paired/nim_audit.py scoped target/new-scoped --out target/scoped-audit.json
```
