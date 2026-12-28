# SlopGate implementation status

The [RC2 results](benchmarks/rc2/README.md) cover 1.4.0-rc.2 and its matching OpenCode plugin.
The [behavior report](benchmarks/behavior/README.md) covers 1.4.0-rc.1.
The [review report](benchmarks/review/README.md) covers 1.3.0-rc.1.
The [specialist guide](benchmarks/specialists/README.md) covers 1.2.0-rc.1.
The [project assistance report](benchmarks/project/README.md) covers 1.1.0-rc.1.
Use [build state](../BUILD_STATE.md) for current packaging and [history](../BUILD_HISTORY.md)
for previous test runs. The historical coverage matrix below describes earlier builds.
The [priorities](PRIORITIES.md) distinguish proposed tools from implemented checks.

## Choosing a workflow

| Situation | Server settings | Operational consequence |
| --- | --- | --- |
| OpenCode | Automatic | Ten tools and a single text rendering. Use grouped calls where appropriate. |
| Recognized Codex, Cursor and Claude Code names | Automatic | Ten tools with structured data and text. |
| Other automation | Automatic | Twenty tools with structured data and text. |
| General work with a text client | `SLOPGATE_COMPACT=1` and `SLOPGATE_TEXT_ONLY=1` | Ten tools in discovery and one rendered answer. Batch inspections and verification. |
| Python bug repair with a fixed local suite | `SLOPGATE_PROFILE=repair` and optionally `SLOPGATE_TEXT_ONLY=1` | Six tools, two existing files, three calls on the direct path. The server performs extra validation. |
| Mixed repository | General workflow and [component suite policy](POLICY.md) | Require each relevant command. Pass the exact argv that was recorded. |

Use one executable per client configuration. The tested Windows binary is in `target/release/slopgate.exe`. The private archive is for local use. No global installation, client restart, paid model fallback, production database access or release signing was performed. Stop a client before intentionally replacing its binary, keep the previous executable and configuration, and start a new verification task after a policy or toolchain change.

## Delivery against the plan

| Workstream | Implemented and checked locally | Remaining work |
| --- | --- | --- |
| P0 · Honest acceptance | Per-command and path-specific suites, baseline and policy checks, runner and environment fingerprints, case and log digests, positive counts, stale and partial receipt rejection. Python, Node, Cargo, Go and Java replay support [specific command shapes](AUTOMATION.md). Python also supports selected mutations. Component suites follow baseline and current imports. | Full structured case evidence for every runner, automatic detection of equivalent mutants, an independent store for hostile code, rule-level precision on new repositories and broader flaky-test detection. |
| P1 · Shorter workflows | Combined begin and reads, guarded single and multiple edits, recovery journal, combined test, verification and optional finish. Adaptive read budgets, diagnostic grouping, conflict previews, compact specialist discovery, suite suggestions and accepted-command hints. | Fewer live model steps and tokens remain unproven. Automatic text-only output currently targets OpenCode. Client identifiers can vary. More client-specific protocol tests and compiler-specific diagnostic parsing are needed. |
| P2 · Speed and execution | Parallel content scans, digest-checked cache, event-driven navigation reuse, indexed graph traversal, process cleanup, Windows suspended launch, workspace policy limits and installer backups. | Cold 10k impact measured below five seconds once. Repeatability remains open. File changes still require content scans. Complete sandboxing, event delivery on network shares, signed release, clean machine and non-Windows runtime qualification remain open. |
| P3–P4 · Languages, databases, browsers | Partial compilation database and TypeScript config probes, thirty language profiles, 40 grammar checks, ten SQL profiles, real fixture execution, shell and terminal checks and three browser engines. | Broader native semantic analysis, package-specific commands, framework builds, full source maps, deployment rehearsals, GUI terminals and assistive technology review. |
| P5–P6 · Wider coverage | Ten regex engines, API and infrastructure examples, Markdown and notebook execution, cross-language tests, 300 real issue records and repository-disjoint holdouts. | No independently solved upstream tickets. The source dataset has a different mix from the planned 300-task behavioral catalog. Licensed and hosted workers, hardware targets, native platform CI and public release review remain outstanding. |

## Tested scope and gaps

- **Languages.** Twenty-five native fixture repairs passed on Windows. They cover JavaScript, Python, TypeScript, Java, C#, C++, C, Rust, PHP, Go, Kotlin, Lua, x86-64 assembly, Ruby, Dart, R, GDScript, VB.NET, Groovy, Perl, Zig, Common Lisp, Elixir, Haskell and Scala. The worker compares three boundary values before and after one guarded edit. All 30 target language grammars parsed their designated positive example. Swift, Nix, VBA, MATLAB and Objective-C still lack verified native execution. Alternate compact Groovy and VBA syntax produced parser limitations. Twelve malformed controls ran, leaving incomplete negative coverage elsewhere.
- **SQL.** All ten profiles passed the static fixtures. MariaDB, Oracle and H2 share approximate grammars. SQLite, DuckDB, H2, PostgreSQL, MySQL and MariaDB ran five data queries and a dialect feature apiece, plus separate temporary data checks. PostgreSQL staging also exercised a TypeScript client and Python API. SQL Server, Oracle, BigQuery and Snowflake have no approved live result. SQL probes return analysis. Running the fixtures does not enable production database writes.
- **Terminals.** Both PowerShell editions, cmd, Bash, sh and dash passed headless stdio and child argument checks. The cmd case excludes literal newlines. The sh executable here identifies as Bash. ConPTY ran CLI help. Zsh and fish remain unverified in both shell groups. The Windows Terminal GUI, WSL, macOS Terminal, iTerm2, Linux desktop, remote shells and container execution still need suitable hosts. CI definitions are not run results.
- **Web and regex.** Chromium, Firefox and WebKit checked label repair, keyboard focus, invalid input, a failed save followed by retry, persistence, reduced motion and layout at three widths. Ten regex engines exercised their own semantics. POSIX support in the probe is restricted to nonempty whole matches. See [capabilities](CAPABILITIES.md).
- **Contracts and files.** Examples cover REST schema validation, SOAP faults under HTTP 200, WebSocket version and cursor handling, GraphQL, Protobuf, a C/Rust ABI, JSON Schema, XSD, CSV, Helm rendering, Terraform validation, Dockerfile parsing, Markdown and isolated notebook kernels. They cover specific cases. No deployment or image build was verified locally.

## Historical release decision

The local candidate meets the replay and seeded-control checks. Text-only grouping cut reply bytes by 70.8% against the frozen previous binary. Rendered text alone fell by 27.9% in bytes. The immediately preceding build already supported grouping. This version kept the same grouped reply size and added 76 bytes to compact discovery. Additional regression checks cost time. The first 10k-file impact request took 5.25 s. Warm impact, range and partial verification p95 values were 3.44, 0.265 and 318.30 ms. The 100k-file cold and warm maps took 48.058 and 2.051 s.

**Do not claim lower live token use or faster live completion.** Earlier OpenCode experiments hit the free quota. The first MCP arm used 105,365 input tokens against 53,690 for plain OpenCode on seven matched attempts. On the earlier build, [local Qwen 4](benchmarks/pilot/README.md) finished 12/12 HumanEval tasks with plain OpenCode in each comparison, 10/12 with optional SlopGate and 7/12 with MCP-only editing. Both assisted configurations took longer and used more tokens. Keep strict Python repair opt-in until complete paired trials on unseen tasks confirm quality and cost. See [how to rerun](../tests/live/README.md).

The [local test guide](../tests/matrix/README.md) explains the worker dependencies and the distinction between missing prerequisites and failures. The [threat model](THREAT_MODEL.md) explains why a job object, an allowlist and a local receipt do not establish a security sandbox.
