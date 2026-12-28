# Project assistance in SlopGate 1.1.0-rc.1

This private Windows candidate extends existing tools. No extra server registration,
model, registry connection or game editor is required for the new analysis.

## What to call

| Goal | MCP call | How to interpret the result |
| --- | --- | --- |
| Find project conventions | `probe {"kind":"project","target":"src/main.py"}` | The layout lists up to eight top-level directories, six languages with file counts, three sample test paths and detected frameworks. Existing suite suggestions still respect policy. |
| Identify framework | `probe {"kind":"profile","target":"nextjs"}` | Choose react, nextjs, fastapi, unity or godot. Root markers and declared dependencies supply evidence. Runtime behavior stays unverified. |
| Review game code | `probe {"kind":"review","target":"Assets/Actor.cs"}` | Look for scene searches and physics updates in frame callbacks, immediate component dereferences and unmatched subscriptions in OnEnable. Check event receiver, member and handler in OnDisable. |
| Review serialized assets | `probe {"kind":"review","target":"Assets/Level.unity"}` | Up to six explicit null script references in Unity text MonoBehaviour records. Also accepts prefab and asset extensions. Binary assets and project-wide GUID resolution are outside scope. |
| Review UI and services | `probe {"kind":"review","target":"src/page.tsx"}` | Prompts include React effect listeners, synchronous calls in async FastAPI code, Godot node lookups and physics, and Three.js resource disposal. |
| Review unused declarations | `probe {"kind":"unused","target":"src/api.py"}` | Suppresses selected dynamic lookups, callback references, exports and shorthand properties. Verify references across files before removing a candidate. No automatic deletion. |
| Inspect workspace dependencies | `probe {"kind":"dependencies","target":"packages/site/package.json"}` | Reports manifest mismatches, supported version ranges, a bounded edge sample and unsupported ranges. Specify the member path when multiple manifests exist. |
| Check changed APIs | `begin_task` before editing, then `verify_slop` | Looks for simple direct Python imports, aliases, positional and keyword changes, and removed relative ES module exports in JS or TS. See contract_change findings and their blocking flag. |
| Diagnose a failure | `run_smart` with approved argv, or `diagnose` on a supplied error | Recovery includes a likely cause and suggested action. Missing imports and syntax errors take priority over assertion summaries. Use read_log for full details. |

## Limits and state

The project summary uses .slopgate/project-layout.json. Changing indexed paths or
framework marker content invalidates the summary. Treat it as local advisory data.
Verification never trusts a cached layout, source preview or prior receipt to run a command.
The existing accepted-suite memory separately checks manifest, lockfile and policy hashes.

Review uses Tree-sitter spans to mask comments and strings, retaining selected quoted
request keys. The generic domain checks share a parse with unused analysis when requested
together. Inspect caches at most 64 files of hints per server, keyed by path and source
hash. Syntax patterns can miss dynamic calls, aliases, interprocedural cleanup and
interpolated expressions. Review prompts do not prove defects. Existing specialized
SQLite and ordering advice uses simpler text checks.

Cross-file checks use snapshots for the task scope. Complex Python signatures,
star imports, path aliases, re-exports, overloads and dynamic dispatch need native checks.
An explicit relative JS import that loses an export can block verification. Ambiguous
extensionless imports and complex Python changes are advisory. Keep independent tests
for behavior that signatures cannot establish.

npm support covers package-lock files with a packages map, including registered members,
hoisted and nested installs, local links and cyclic dependencies. Exact numeric triples,
caret, tilde, comparison sets and alternatives with full versions are supported.
Unsupported forms need the package manager. npm traversal stops after 256 entries
or 512 edges and displays up to 12 edges. Overrides and optional installs can explain
apparent conflicts. Cargo looks for an adjacent lock or a root workspace with explicit
or single-level wildcard members. Inherited declarations use workspace.dependencies.
Cargo reports a sample of lock edges across the workspace and checks for a matching
version by package name. It cannot identify every feature-specific resolution.
Neither check downloads packages or assesses advisory freshness.

Repeated failure guidance uses the command, primary error and test snapshot, where
available. A successful command or new task clears the consecutive failure state.
Compact previews shrink on repeats. Explicit commands still execute and receive
fresh log IDs. No automatic edits, installation or permission changes occur.
CLI JSON, MCP tool errors and nested stages use status, code and message. Selected
errors also include next. Protocol-level errors retain JSON-RPC semantics.

## Reproduction

Build the locked release with the platform compiler. Use a fresh output path for each run.

~~~text
python tests/assistance.py --out target/assistance-new.json
python tests/project_assistance.py --binary target/release/slopgate.exe --out target/project-new.json
python tests/assistance_cost.py --binary target/release/slopgate.exe --previous PREVIOUS_EXE --out target/cost-new.json
python tests/validate.py --out target/validation-new
~~~

The previous executable for the cost sample has SHA-256 prefix 8ab7b254a1a0.
The two release test scripts run in the desktop CI matrix. Local results cover
Windows only. No game engine, remote client, hosted CI or live model was used
for these feature tests.

## Measured results on Windows x64

[128 Rust tests](rust.json), [eight validation stages](validation.json),
[45 assistance calls](assistance.json) and [five project test groups](project.json)
passed. The [client tests](automatic.json) use 12 simulated configurations and
four reference-assisted repairs. [15 negative controls](completion.json) and
[four replay checks](replay.json) rejected completion. The [ledger](ledger.json)
records the executable, source inputs and report hashes.

[Local cost comparison](cost.json) ran the previous and current builds twice
each in reverse order on the second pair. Each session read 21 pages of a
300-function TypeScript file, then ran the same failing 12-test suite three
times with distinct log IDs.

| Measure | Previous | Candidate |
| --- | ---: | ---: |
| First page, mean ms | 31.74 | 24.38 |
| Warm pages, mean of two medians in ms | 0.422 | 0.454 |
| Total rendered bytes for three failures in first session | 3011 | 2073 |

The first failure includes more guidance. Repeated failures use smaller previews.
The page sample contains no review matches. Cold parser overhead can be higher
on files that trigger rules. These two local sessions per build measure rendered
text and elapsed time, not provider token usage or typical project performance.
