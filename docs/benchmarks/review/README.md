# Review and recovery in SlopGate 1.3.0-rc.1

Use the [current build report](../../../BUILD_STATE.md) to check the executable
and [build history](../../../BUILD_HISTORY.md) to compare earlier candidates.
Run `probe {"kind":"client_health","target":"0338ba125f55"}` to compare the
connected executable. Existing clients must start the new binary to pick up these changes.

## Working on a refactor

1. Capture the public API with `begin_task` before editing.
2. Call `check_callers {}` after editing. Compact clients can first request
   `probe {"kind":"specialist","target":"check_callers"}`. Inspect relative Python
   imports, module aliases, direct keywords and JS/TS namespace references.
   Removed members and changed argument counts can be advisory. Confirm with
   native tests. Shadowing, re-exports and type resolution can change the answer.
3. Use the following probes with a project-relative target. Review prompts
   cannot establish runtime behavior or determine that deleting a symbol is safe.
4. Run an approved suite. Check the primary cause and failing case before repeating
   it. `run_smart` always executes an explicit command. The OpenCode repair plugin
   warns on the second matching failure in a turn. Follow the
   [trusted test setup](../specialists/README.md) for independent acceptance.

| Probe kind | Example target | What to inspect |
| --- | --- | --- |
| project | src/main.tsx | Candidate entry points, manifest paths, test naming patterns, framework markers and suggested suite. |
| profile | react, nextjs, fastapi, godot or unity | Detected root marker, existing framework files and concrete checks. File hints alone do not establish framework use. |
| review | src/Page.tsx | Parsed spans mask comments and strings. React effect checks compare event, receiver, callback and capture argument with a returned cleanup. Indirect callbacks may still need review. |
| lifecycle | Assets/Actor.cs | Unity event operators and AddListener pairs, component dereferences and physics in frame methods. Check null script IDs and zero GUIDs in text prefabs. |
| lifecycle | scene.js or node.gd | Three.js disposable resources including composition and environment helpers, animation loops, Godot signal cleanup and movement callbacks. Verify indirect ownership in the engine. |
| unused | src/hooks.py | Suppress selected module exports, named callbacks and reflection keys. File-local occurrence counts cannot resolve dynamic names across a codebase. |
| dependencies | nested/apps/site/package.json | Search ancestor npm locks for the member, follow workspace links, check partial, wildcard, full hyphen, caret, tilde and comparator ranges. Transitive warnings include the parent. Review unsupported ranges separately. |

## Diagnostics and state

The diagnostic ranking favors configuration and environment failures over downstream
assertions. A missing fixture is distinct from a missing import. Structured tool
errors carry a status, code, redacted message and next step. Short client presentations
can summarize these fields.

The advisory layout in `.slopgate/project-layout.json` is refreshed when indexed paths
or framework markers change. The server keeps up to 32 review, lifecycle and unused
results keyed by path, kind and content hash. It reads the source before a cache hit.
Dependency checks reread the lock. These hints never authorize a command or count
as fresh test evidence.

## Checks and measurements

[Project regressions](project.json) cover reviews, callers, dependencies, layout
and recovery. [Paired samples](cost.json) compare the previous 1.2.0-rc.1 executable
and this build in alternating order twice per build on Windows.

| Local stdio measurement | Previous | Current |
| --- | ---: | ---: |
| Median repeat review time in each run, ms | 12.938 / 12.045 | 0.659 / 0.401 |
| First review time in each run, ms | 28.438 / 28.710 | 29.934 / 27.933 |
| Rendered bytes across three failed commands | 2,073 | 1,832 |

The fixture used 300 TypeScript functions and 12 failing Python assertions.
All three command IDs must differ. An edit must invalidate a cached review.
Timing is descriptive. CI checks output size, freshness and correct findings.
No live model token usage or editor performance was measured.

Additional reports cover [Rust](rust.json), [release validation](validation.json),
[45 assistance calls](assistance.json), [project automation](automation.json),
[client profiles](automatic.json), [acceptance and challenges](specialists.json),
[negative replay](replay.json) and [completion](completion.json).
The [ledger](ledger.json) binds reports to the tested executable.

To rerun locally, use a fresh output path for each report.

```sh
python tests/project_assistance.py --binary target/release/slopgate.exe --out target/review-check.json
python tests/assistance_cost.py --binary target/release/slopgate.exe --out target/review-cost.json
node --test tests/compact_reads.mjs tests/retry_loop.mjs
```
