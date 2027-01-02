# Capabilities and limits

See [verified combinations](IMPLEMENTATION_STATUS.md) and [RC2 evidence](benchmarks/rc2/README.md). The CLI and MCP use the same Rust engine.

## Behavior specialists

The [behavior guide](benchmarks/behavior/README.md) documents public Python and
JavaScript knockout checks, operator-pinned private contracts and scoped feature
maps. Use `probe` with `kind=specialist` to expose one tool at a time.
Follow `nextCursor` when more than 20 tools are active.

The RC2 `challenge_tests` tool also accepts a bounded subset of single-argument numeric TypeScript functions and Go functions with an `int` parameter and result. Use a compatible Node test runner with TypeScript support or Go's JSON test runner. These disposable probes identify weak tests. A detected mutation alone does not establish independent acceptance.

## Project assistance

See the [current usage guide](benchmarks/review/README.md) for project, profile,
review, unused and dependency probes, cross-file verification and failure guidance.
Starting the new binary requires no change to tool names or arguments.

For a [review of changes since task start](CHANGE_REVIEW.md), use
`probe {"kind":"change_review"}`. The optional `target` limits the displayed
files to a path or directory. For a single test file without an active task,
`kind=review` can flag a numeric assertion about a named constant.

Use `probe {"kind":"specialist","target":"record_review"}` to discover the
optional local history writer. Call `record_review` with an empty object to
sample the active task. `probe {"kind":"review_history"}` reads saved samples
without rescanning the project. See [history limits](CHANGE_REVIEW.md#comparing-tasks).

## Discovery

The stdio server supports the initialize and initialized handshake and per-request version metadata. Protocol versions listed in the source are 2026-07-28, 2025-11-25, 2025-06-18, 2025-03-26 and 2024-11-05. Version negotiation in the server alone cannot demonstrate client interoperability.

At startup the server reads the exact client name in `initialize.params.clientInfo.name` without storing it on disk. Matching is case insensitive. A new initialization replaces the old selection. Clients without an initialization exchange can send a name in `_meta["io.modelcontextprotocol/clientInfo"]` on each request. This optional hint applies only to that request. A name is never authority to execute code, edit files or accept work.

| Connection or optional setting | Discovery | Reply |
| --- | --- | --- |
| `opencode` | 10 common tools | Text only for normal calls. `full=true` also returns structured content. |
| `codex`, `codex-mcp-client`, `cursor`, `claude-code` | 10 common tools | Text and structured content |
| Unknown or missing name | 20 entries including aliases | Text and structured content |
| `SLOPGATE_COMPACT=1` | 10 entries | Common edit and verify operations. Other actions stay callable by name. |
| `SLOPGATE_PROFILE=repair` | 6 entries with smaller schemas | Python regression repair with two existing files and an explicit suite |
| `SLOPGATE_TEXT_ONLY=1` | Same discovery | Send one rendering for clients that otherwise forward both fields. Disable for clients expecting structured content. |

Set either presentation switch to `0` to explicitly disable that optimization. A client that requires every specialist tool in discovery can force the full list with `SLOPGATE_COMPACT=0`. The bundled launchers can select repair mode from the project layout and existing policy. Direct server registration still requires an explicit repair profile. Identity matching cannot tell whether a client actually forwards both representations to the model. OpenCode 1.19.6 was checked with its local CLI. The other names were exercised through protocol fixtures only. A renamed client or proxy can fall back to compatibility behavior.

The compatibility catalog includes `begin_task`, `repo_map`, `inspect`, `impact`, `patch_exact`, `recover_batch`, `run_smart`, `read_log`, `find_docs`, `diagnose`, `consult_playbook`, `verify_slop`, `trace`, `finish_task`, `regenerate_artifacts`, `curl_verify`, `probe` and `check_acceptance`, `challenge_tests` and `check_callers`. The old aliases `verify`, `regenerate` and `playbook` still dispatch. See the [specialist guide](benchmarks/specialists/README.md) for compact discovery, lifecycle review and client health. Check `tools/list` for available arguments in each profile. CLI `doctor` reports environment detection. Use `slopgate --json report --kind capabilities` for runtime profiles.

See [automation](AUTOMATION.md) for on-demand specialist discovery, project and suite detection, context budgets, event monitoring, error recovery and exact native replay command shapes.

## Shared headers

For a `.h` file, detection defaults to C. C++ clues include templates, namespace declarations, named classes and `std::` references. Objective-C declarations such as `@interface` also affect detection. The scanner skips ordinary comments and quoted strings. An `extern "C"` guard alone keeps the C default. Macros, mixed-language headers, raw strings and build flags can still make a standalone parse ambiguous. Confirm with the owning project's compiler. Existing indexes rebuild once to refresh cached language choices.

## Probe examples

Supply one object per call. Fixture text, patterns and SQL are data. Browser and SQL probes do not run arbitrary page or database scripts.

```json
{"kind":"profile","target":"python"}
```
```json
{"kind":"syntax","target":"src/main.tsx"}
```
```json
{"kind":"config","target":"config/settings.yaml"}
```
```json
{"kind":"sql","dialect":"postgres","target":"SELECT id FROM orders WHERE total > $1"}
```
```json
{"kind":"regex","engine":"rust","target":"item-([0-9]+)","sample":"item-042","replacement":"id:$1"}
```
```json
{"kind":"html","target":"<label for='missing'>Email</label><input id='email'>"}
```

Grammar results distinguish parse errors, incomplete scans and unsupported inputs. Structural or lexical extraction can miss conditional imports and generated code. Semantic resolution and runtime correctness require native tools. SQL grammar approximation is explicit for MariaDB, Oracle and H2. Native SQL and browser behavior is exercised by [separate test workers](../tests/matrix/README.md). The browser probe itself returns a plan.

Native regex workers run fixed programs under command policy. Engine-specific spans, flags, replacements and Unicode indexing can differ. POSIX workers report nonempty whole matches only. Missing tools, rejected requests and timeouts cannot establish a match.

## Commands and evidence

Recognized forms include Cargo test, pytest, unittest, Node test, Go test with JSON, CTest, dotnet test, PHPUnit, RSpec, Mix test and verbose prove. Prefer `go test -json -count=1 ./...`. Cached Go result summaries receive no credit. Use verbose TAP for prove. Runner recognition alone grants no permission. See [policy](POLICY.md).

Unittest uses a case reporter. Pytest and CTest use fresh JUnit XML and .NET uses a single TRX report. Selected Node TAP, Cargo integration, single-package Go JSON and single-file Java TAP invocations record native case identities. Other adapters inspect runner events or complete summaries. Support varies by version and output language. Unsupported summaries, duplicate IDs where available, empty runs and truncated required results cannot satisfy the gate. A nonzero pass count in the ordinary workflow can coexist with skips. Strict replay requires stable identities and zero skips or errors.

## Integration

Hook installation merges project settings and saves backups. Cursor and Claude Code can use the blocking wrapper when their host configuration loads it. Grok uses Cursor-style configuration. An OpenCode MCP registration remains voluntary. Installation smoke tests use disposable destinations and leave running clients alone. GUI enforcement and other editor hosts need independent tests.
