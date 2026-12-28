# Automatic setup and remaining gaps

## Automatic launcher workflow

Both launchers ask the binary for a read-only decision before starting OpenCode. Run `slopgate --root PROJECT --json workflow` to inspect it. Automatic selection applies to new launcher sessions. Existing manual registrations keep their settings.

| Project | Selected behavior |
| --- | --- |
| Exactly one recognized source file, no project metadata, no Git ancestor, no configured test command | Native OpenCode, without injecting an MCP or plugin entry. Use `--general` to keep SlopGate available. |
| Small flat Python project with tests, one to four source modules, and exactly one supported test command in a trusted external policy | Repair profile with six tools, a brief repair instruction and duplicate-read compaction. |
| Mixed language projects, other layouts, uncertain matches | General MCP registration and read compaction. |

Automatic repair recognizes `python -m unittest discover -s tests`, `python -m pytest` and `python -m pytest -q`. It requires an existing test_*.py file under tests. Configuration errors stop automatic selection. The launcher never writes or expands a policy. Both `--general` and `--repair` override detection for a single session. Repair mode assumes a known production path and an existing regression file. The model may still choose native tools. Verify the receipt before relying on local gate results.

## Repair feedback

In a Python repair the server uses the initial source inspection to highlight relevant test risks and can repeat a hint after a failure. For lookups it checks up to four simple local Python imports, limiting each preview to the first 40 lines and a 1,600-byte budget. A direct return using upper, lower or casefold can identify the expected stored key format. Only the inferred format is added. Inspection uses normal workspace path checks and redaction. No helper executes during inspection.

For SQLite inserts it suggests testing the production entry point and registering cleanup before assertions. Other hints cover integer conversion, percent encoding, decimal inputs and merged ranges. These are syntax-based suggestions. Project-specific contracts take precedence. Dynamic imports, wrappers and unfamiliar syntax can limit detection. The repair profile rejects identical search and replacement text before writing or running a command. Use run_smart when a new run without an edit is intentional.

## OpenCode 2

The launchers detect the CLI version. With v2 they start a standalone server so the session receives the inline settings even when the background service is running. SlopGate tools appear by name. The context plugin suggests read-only exploration in Plan and guarded changes in Build. It never starts a tool call or grants permissions. The model can still choose native tools.

For a persistent v2 setup, merge the following example into your OpenCode settings. Replace both paths. Keep the plugin directory next to the supplied `.mjs` files. Remove any older SlopGate entry from `mcp.slopgate` and any single-file SlopGate path from `plugin`. Preserve unrelated settings.

```json
{
  "mcp": {
    "servers": {
      "slopgate": {
        "type": "local",
        "command": ["C:/Tools/SlopGate/slopgate.exe", "serve"],
        "codemode": false
      }
    }
  },
  "plugins": ["C:/Tools/SlopGate/opencode-v2"]
}
```

Run `opencode mcp list` and `opencode plugin list` in the project to check the background service. For a launcher session use `--check` instead. On v2 it checks the tool count during agent discovery because a cold standalone server can return an empty list before loading finishes. No model request is needed for these checks. To check actual use, look for `slopgate_repo_map` or `slopgate_inspect` in a new Plan session about project code. A successful connection alone does not demonstrate use or verification.

### Repeated reads in OpenCode 2

The plugin temporarily omits `slopgate_inspect` from the next model request after eight consecutive inspections of one file or two duplicate results in the same run. Exact repeats keep the version header. A different file, changed version, explicit refresh, cursor, grouped read, other tool result or new user turn resets the inspection count. Four consecutive repository maps similarly pause `slopgate_repo_map`. The plugin suggests using the evidence already collected or searching for a specific missing fact. Native tools, project permissions and saved history stay intact.

These limits apply between model requests. Calls already dispatched together can finish. Other MCP clients and the v1 plugin do not use this behavior.

See the OpenCode documentation for [MCP settings](https://opencode.ai/docs/mcp-servers) and [plugin directories](https://opencode.ai/docs/plugins).

## OpenCode read compaction

Both launchers load a session plugin when registering SlopGate. It compares complete numbered native reads with matching inspection output in memory and preserves the edit guard. Partial reads, changed bodies and intervening non-read tools prevent that match. Manual MCP registration alone does not load this plugin. It cannot cancel a tool call already made. The repair plugin asks the agent to derive expected results from the request. It adds an advisory warning on the second matching failure in one turn. Reads, diagnosis, caller checks and repository navigation preserve the sequence. Edits and other commands reset it. A warning does not terminate a client or change a receipt.

## First use

Extract the Windows package, double-click **OpenCode.cmd** and select a trusted project. It passes an in-memory MCP entry to the installed OpenCode CLI with the absolute binary and project paths. No PATH or configuration file is changed by the launcher. OpenCode can still create its usual local state and use project settings. Existing inline settings stop the Windows launcher. The Python alternative can merge them when no SlopGate entry already exists. Both launchers are optional for clients already configured.

## What happens on connection

Once SlopGate is registered, the server chooses its presentation on every new connection. No project scan, settings rewrite, environment switch or provider call is needed. OpenCode gets ten tools and a text reply. Codex, Claude Code and Cursor names listed in [capabilities](CAPABILITIES.md) get ten tools with structured data preserved. Unknown clients get the compatibility catalog. Passing `full=true` on a general tool retrieves a detailed result. A client can override the default if it depends on an unusual response format.

When the active policy explicitly sets `allowed_commands` to an empty list, general discovery omits `run_smart` and the patch options that require execution. For inline replacement supply `path`, `expected_hash`, `search` and `replace`. To add text to the end of an existing file, use `path`, `expected_hash` and `append` alone. Include needed newlines. The same request cannot also run tests, change scope or replace another span. Existing bytes are preserved, including CRLF line endings.

With commands disabled, compact text clients receive a short path-specific version key. Copy it unchanged to `expected_hash` on the same connection. The server looks up the full SHA-256 and checks it before writing. A reconnect or eviction from the 256-entry session map requires a new inspection. A full digest is also accepted. A native editor is outside MCP visibility. Prefer a single read and edit path for each file version.

The full catalog retains staged file replacement. Existing clients can continue to call supported operations. A combined edit and test request that policy forbids fails before writing. A saved change still requires evidence before it can be accepted. The explicit strict repair profile keeps its test requirements.

In text-only sessions a repeated patch failure on the same path returns a short stop message. Repeated identical verification results carry a reminder to stop and address the blocker. The server still checks each request against current files. These hints cannot force a client to stop issuing calls.

Client detection only affects presentation. The server cannot discover what a proxy ultimately sends to a model. It cannot replace a running installation, register itself inside an unopened client, grant itself extra command rights or infer that a Python-only workflow is appropriate merely from a filename. The general compact profile can advertise individual specialist operations during an initialized connection. The [automatic checks](../tests/live/automatic.py) exercise error reporting, write guards, full reads, new sessions and four complete fixed repairs.

## Project detection and evidence

`begin_task` uses the declared scope or initial read paths. When verification needs tests it can also use the actual changed paths. `probe` with `kind=project` and a relative file target returns a proposed suite and available build context. None of these actions starts a command.

| Input | What the server does |
| --- | --- |
| Existing policy | Proposes a single matching policy command when available. Required suites remain mandatory. A suggestion never expands permission. |
| Cargo manifest | Uses the nearest manifest, including nested packages. Requests locked mode when a nearby or root lockfile is present. |
| Python | Looks for pytest configuration or a pytest requirements entry. Restricts the proposed invocation to the nested package directory when applicable. |
| Root Node, Go, Mix or PHPUnit project | Recognizes the standard Node test script, Go module, Mix manifest or PHPUnit configuration. Never copies an arbitrary package script into the command. |
| Ambiguous or unsupported routes | Leaves out the suggestion. Distinct packages, unsupported nested runners and multiple applicable policy routes can require explicit selection. Tool presence and successful execution still need confirmation. |

A successful finish stores up to 32 command digests in `.slopgate/suite-hints.json`. They include the policy hash and the indexed manifest and lockfile hashes. Matching generated proposals can carry a previously accepted label. Changes anywhere in those inputs invalidate the label. A new acceptance replaces the hints. The file never supplies executable arguments or evidence.

Where a component policy exists, verification and finish follow reverse file imports and known test-file links using both the original and current graphs. This covers deleted dependencies and transitive importers. Unresolved dynamic imports, generated dependencies and framework routing can escape that analysis. Keep global suites for those cases. No dependency inference removes a required check.

## Specialist tools and recovery

Use `probe` with `kind=specialist` and `target=list`, then set the target to the desired tool name. The result is the original schema. On an initialized compact connection, the server also announces a changed tool list. Clients that refresh can then display the tool until the next initialization. Stateless calls only receive schema information. The specialist must be called under its own name. A discoverable tool can still be denied by the client or server. The dedicated six-tool repair profile stays fixed.

Stale cursors and failed exact matches can return fresh redacted excerpts, hashes and a continuation. Review changes before retrying. The server never overwrites a conflict automatically. For interrupted edits, review the actual `.slopgate/batch.json` locally. Use `recover_batch` with its SHA-256. A mismatched journal or intervening file edit prevents restoration.

## Regression replay

Use `strict_repair=true` and an explicit `required_suites` list in the general profile. In addition to local Python unittest and pytest, these exact command shapes support case reports and twice-repeated original-source runs.

| Runner | Command example | Assertion evidence |
| --- | --- | --- |
| Node | `node --test --test-reporter=tap price.test.js` | One explicit test file, flat TAP cases, assertion code and test failure type |
| Go | `go test -json -count=1` | One package at the root, uncached JSON events, edited test file and a got/want or got/expected diagnostic |
| Cargo | `cargo test --offline --locked --test price` | One integration target in `tests/price.rs`, standard libtest output and an assertion panic in that test file |
| Java | `java -ea PriceTest.java` | One root-level source launcher test with a direct Java assertion in main and a one-case TAP transcript. The red stack frame must match the assertion line. See [fixture](../tests/automation.py). |

The runner must produce the same case identities and stable failing selection, with no skips, cleanup errors or truncation. Unsupported formats can produce UNVERIFIED. Use offline dependencies. Temporary copies include indexed project files and exclude build output and ignored dependency trees. They provide no hostile-code isolation. The Java adapter does not run arbitrary JUnit or Gradle projects. Mutation checks remain Python-specific. Repeated assertion failures support the regression claim. Other bugs can remain.

## Build context and latency

The syntax and project probes look up ancestor `compile_commands.json` and `tsconfig.json` files. They inspect C and C++ modes, standards, local include paths and define counts. An unambiguous same-stem translation unit may help select the header grammar. TypeScript JSONC supports a subset of compiler options and reports inheritance. The probes never execute compile database strings, print macro values, follow external configuration or claim native success. Missing flags, multiple build variants, macro expansion, compiler extensions and inferred headers require compiler review.

In a persistent process, cached navigation for 256 to 20,000 files under 32 MiB uses filesystem events when possible. A marker in the internal directory checks event delivery. Bursts invalidate once. Changes trigger a full content check with reuse of unchanged declarations. Failed registration, watcher errors, overflow, late markers and periodic refresh fall back to scans. Navigation is advisory. Test receipts, verification and finish still require fresh content hashes.

Reads reserve less space for generated lockfiles and narrow selections. Failure previews group identical diagnostics and keep a log identifier. Gate text combines shared remediation while preserving file locations and missing suites. Use cursors, `read_log` or `full=true` for additional context.

## Verification

Run `python tests/automation.py --binary PATH` with Python and pytest, Node, Go, Rust and JDK 25 available. This drives real stdio calls and local processes. `cargo test --test dependents` covers deletion, transitive imports and navigation parity after rapid writes, preserved timestamps and renames.

`python tests/live/bench.py --automatic --fresh --out target/control-new.json` runs offline calibration for two separate tickets. With explicit provider authorization, adding `--live` runs the paired OpenCode experiment using identical user prompts and baseline permissions. Only the MCP arm receives the permitted MCP tools. `--previous PATH` includes an earlier server. The report retains incomplete attempts and model usage where reported. Calibration and trace replay cannot measure model savings.

## External coverage

Licensed runtimes, hosted databases, other operating systems and interactive terminals need their own test environments. See the [coverage status](IMPLEMENTATION_STATUS.md) and [evidence](benchmarks/implementation/README.md).
