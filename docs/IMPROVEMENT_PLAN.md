# SlopGate improvement plan

> This is the original planning document. See [implementation status](IMPLEMENTATION_STATUS.md) for tested behavior, remaining work and [current results](benchmarks/implementation/README.md).

18 December 2026 · Proposed work · [Coverage and acceptance matrix](COVERAGE_MATRIX.md)

**First milestone.** Close the two known false passes, establish trustworthy regression evidence, and reduce how often a model has to interpret a tool result. Start Linux and macOS CI in the same milestone. Expand coverage through a shared adapter contract once those checks work.

## Baseline and targets

The [last paired run](benchmarks/rerun/README.md) compared one free OpenCode model on four synthetic Python services. Both arms passed all hidden implementation checks. SlopGate accepted all four assisted repairs, but two failed independent test-quality grading. The [20 negative controls](benchmarks/rerun/controls.json) only measure known weakness patterns.

| Four tickets | Plain OpenCode | Current MCP | Proposed first target |
| --- | ---: | ---: | ---: |
| Hidden implementation passes | 4 | 4 | 4 |
| Strict passes including test quality | 3 | 2 | 4 |
| Original bugs reproduced by assertion | 4 | 3 | 4 |
| Seeded faults detected | 8/9 | 7/9 | 9/9 |
| CLI seconds summed | 365.13 | 356.52 | ≤310 |
| Model steps | 34 | 39 | ≤30 |
| Tool calls / errors | 50 / 9 | 48 / 7 | ≤40 / ≤2 |
| Tool output bytes | 17,234 | 13,215 | ≤10,000 |
| Input / output tokens | 40,491 / 4,875 | 47,097 / 5,140 | ≤36,000 / ≤4,500 |
| Cache read / reasoning tokens | 168,960 / 11,762 | 213,504 / 8,612 | ≤150,000 / ≤9,000 |

These budgets are diagnostic goals. Keep user messages, model steps, tool calls, wire bytes and provider token fields separate. Track time to first useful result and total completion. A failed task that ends early earns no efficiency credit.

## Release criteria

1. **Integrity.** No accepted stale, cross-task, tampered, partial, skipped-only, empty or truncated required evidence in conformance tests. No lost user edits, escaped writes or returned fixture secrets. One failure blocks promotion.
2. **Quality.** Every positive control passes. Negative controls and independently seeded defects fail for their intended reason. Strict live success must match or beat both plain OpenCode and the previous release. Investigate every gate PASS rejected by the independent grader. Require positive, negative, legacy and unseen cases per blocking rule.
3. **Efficiency.** On a broader holdout aim for 15% fewer input tokens, 10% fewer output tokens, 15% fewer model steps, 25% fewer tool bytes and 10% lower median time than plain runs. Cap p95 time regression at 5%. Include failed attempts in cost per strict success. Never promote on speed alone.
4. **Coverage.** Publish verified combinations with OS, architecture, runtime, framework, fixture revision and date. A missing required tool, credential, budget or worker produces UNVERIFIED.

## Support contract

Track **recognized**, **parsed**, **native checked**, **behavior tested** and **independently verified** separately. Record unavailable, unsupported, stale, partial and not applicable distinctly. The [matrix](COVERAGE_MATRIX.md) names tools and distinguishing tests.

- Recognition includes language, dialect, version, project boundaries and confidence. Prefer explicit configuration, then manifests and content, then extension. Ask only when ambiguity affects correctness or permission.
- Parsing requires accurate ranges, symbols, imports, dependencies, malformed-input recovery and source maps. Label lexical fallback. A compiler check requires actual execution on the declared target.
- Behavioral evidence includes test identities, nonzero executions, failures, errors, skips, filters, duration and exit status. Independent verification adds replay, differential checks or holdouts.
- A documentation-only change can use link, schema and example checks. Behavioral changes require meaningful execution by default even without the word “test”. Record exceptions separately. A static pass cannot meet a runtime requirement.

## Delivery sequence

Estimates assume three engineers covering core, adapters and validation, part-time specialists and available CI. Re-estimate after the first three adapters. A useful first wave is estimated at 10–14 weeks. Full coverage is a 6–12 month planning range contingent on licensing, hardware, runner access and measured defect rates.

| Order | When | Lead | Exit decision |
| --- | --- | --- | --- |
| P0 | Weeks 1–2 | Validation + core | Reproduce both false passes. Freeze graders and baselines. Require valid regression evidence. Start three-OS smoke jobs. |
| P1 | Weeks 2–4 | Core | Bounded replies, strict schemas and recoverable edits. Compare client traces and payloads. |
| P2 | Weeks 3–6 | Platform + core | Verify incremental index parity, execution isolation, versioned receipts and platform-specific process tests. |
| P3 | Weeks 4–8 | Adapters | Pilot Python, Rust, TypeScript, SQLite, Bash and PowerShell through one interface. Prove missing dependencies stay visible. |
| P4 | Weeks 7–14 | Adapters + validation | Complete wave A, HTML/CSS, core regex engines, terminal profiles and one cross-language application. Ship verified subsets only. |
| P5 | Months 4–6 | Adapters + specialists | Complete wave B, remaining regex engines, API/configuration and infrastructure fixtures. Expand real-repository holdouts. |
| P6 | Months 6–12 | Platform + specialists | Qualify wave C, cloud and licensed workers, hardware-dependent targets and recovery. Publish remaining limitations. |

## P0 · Make acceptance trustworthy

Start in [engine.rs](../src/engine.rs), [evidence.rs](../src/evidence.rs) and [exec.rs](../src/exec.rs). Replace keyword-based requirements and the single latest matching run with an explicit list of required suites derived from risk, changed components, acceptance and trusted policy. Retain the latest result per suite and filter. A passing narrow rerun cannot clear an unrelated failure. Reject corrupt task state instead of silently falling back to an ad hoc check.

Bind receipts to task, baseline, source and test hashes, dependency locks, runner identity and version, invocation, selection, environment fingerprint, target, policy and result artifact. Use monotonic sequencing and atomic writes. Prefer machine-readable results in a fresh per-run directory. Cross-check process exit, artifact age, test IDs, counts, skips and retries. Ignore success text printed by arbitrary commands. A local digest cannot defend against a hostile same-user process.

**Reproduce first.** Capture the exact edited test and a matching assertion failure before the fix. If production was edited first, overlay only the proposed tests onto an isolated copy of the captured pre-edit tree, including user changes. Never reset the active worktree. Run the same test after the repair and require the affected suite to pass. Changing the test invalidates prior failure evidence. Errors, timeouts, unrelated assertions and flaky reruns cannot establish reproduction.

For new behavior use a specification oracle or negative example. For behavior-preserving refactors require differential parity. Only run authorized deterministic commands on a disposable copy. If replay needs a live service, use a disposable substitute or return UNVERIFIED. Keep hidden checks outside the agent workspace.

| Failure observed | General fix | Proof required |
| --- | --- | --- |
| IDs increased with timestamps, hiding a bad comparator | Vary fields independently, reverse secondary order, shuffle inputs and test absent keys. | Reject ID-only, inclusive and wrong-direction variants. Confirm stable order, no gaps, no duplicates and no input mutation. |
| SQLite cleanup masked a real assertion on Windows | Register cleanup before assertions. Release handles in reverse acquisition order before deleting files. Report primary and cleanup failures separately. | Inject mid-test failure with two connections on each OS. Require the original assertion and successful file removal. See [Python SQLite handling](https://docs.python.org/3/library/sqlite3.html). |
| Broad SQL suppression passed duplicate-only checks | Keep rule 102. Add dialect-aware extraction and checks for independent constraints, retries and transaction ownership. | Both duplicate-only commands succeed. Only targeted handling passes the constraint and rollback oracle. |
| Disconnected tests survived broken code | Retain literal checks. Compare changed assertions, link tests to affected symbols and mutate selected changed predicates, constants and error paths. | Reject unrelated variables, mocks returning the expected answer, swallowed errors and stale snapshots. Exclude equivalent mutants only with recorded review. |
| Rule fixtures overstate precision | Audit every catalog entry for example-specific names, language filters, hardcoded analysis defaults and wrong file attribution. Distinguish newly introduced from preexisting issues inside a changed file. | Measure precision, recall and false positives by rule on independently authored repositories. Demote noisy checks to advice. |

## P1 · Reduce turns, retries and noise

Keep legacy tools available. Build one workflow behind [mcp.rs](../src/mcp.rs), [engine.rs](../src/engine.rs) and [patch.rs](../src/patch.rs). Pin negotiated protocol tests for each supported client using the applicable [MCP tools specification](https://modelcontextprotocol.io/specification/2025-11-25/server/tools). Treat unconfirmed protocol variants as experimental.

1. **Begin and inspect.** Return the task ID, dirty-file warning, relevant symbol spans and hashes, and the proposed native test command. Use related reads within one byte budget. Measure how often the next call requests unchanged content.
2. **Edit and reproduce.** Support an optional batch of guarded test edits and an explicitly requested reproduction command. Validate every path, scope, hash, span, overlap, replacement and encoding before writing. Use a journal, same-directory staging and rechecks. Recover safely after interruption. Never overwrite concurrent edits. Require an explicit empty replacement for deletion.
3. **Patch, verify and finish.** Apply the repair, rerun the required checks, return the gate decision and optionally finalize in one explicit request. Preserve stage-level evidence and partial failures. Finalize only when every required result is fresh. Keep the separate finish tool.
4. **Recover precisely.** On failure return the root cause, file, line, failing test, expected/actual excerpt and one next action. On stale edits return the changed span. Detect repeated failed actions by task, input, file hash and actual error. Allow corrected calls. Retry only transient, idempotent work with a bounded backoff.

Target three client calls for an uncomplicated repair when supported. Measure model steps separately. Never conceal model calls inside tools. Compare the unchanged client workflow first. Then evaluate clients that opt into batching as a separate experiment.

**Output budgets.** Start at 250 UTF-8 bytes of model-facing text for routine success, 1,200 for a typical failure and 4,096 for a default source page across all related paths. Measure the entire serialized reply and provider tokens separately. Preserve blockers, skipped checks, missing evidence, first actionable error, omitted counts and continuation even if the budget must expand. Use brief text and typed fields. Avoid echoing large data twice when the client permits. Keep full detail opt-in. Offer compact discovery with canonical actions and a compatibility mode. Measure schema tokens at startup.

**Readouts.** Group duplicate compiler cascades by root cause. Keep up to three independent actionable errors before paging. Use stable cursors tied to the content hash, range and query. Support progress through a single long line, detect stale cursors and avoid pagination loops. Index log offsets at write time. Read only requested blocks and redact before slicing, including secrets split across boundaries. Keep raw logs local with access controls and expiry. Limit trace history by task. Never suppress a new failure merely because a prior message looked similar.

**Protocol and reliability.** Validate every argument type, bound and enum before casts, including ranges, depth, ports, statuses, timeouts and array lengths. Reject unknown command forms and inconsistent patch inputs. Return specific errors without crashing the server. Test malformed JSON, oversized requests, cancellation, concurrent calls, missing IDs, initialization order, stdout purity and client reconnects. Exercise the real stdio server, not just the in-process dispatch helper.

## P2 · Local performance and platform reliability

| Area | Implementation | Required measurement or failure test |
| --- | --- | --- |
| [Index](../src/index.rs) | Wire persistent storage into the normal engine path. Key entries by content, parser version and configuration. Coalesce file events, handle renames and deletions, rebuild after watcher overflow or corrupt caches. | Compare cold and warm results byte-for-byte on 1k, 10k and 100k-file trees. Include clock skew, rapid edits, nested ignores, submodules and multiple worktrees. |
| [Graph](../src/graph.rs) | Replace repeated vector searches with node and edge indexes plus forward/reverse adjacency. Recompute touched components and cache cycles. Track dynamic edges as uncertain. | Seed cycles, generated clients and cross-package dependents. Require complete known dependency recall. Widen selection when uncertain. |
| [Verification](../src/engine.rs) | Reuse one immutable snapshot per stage. Avoid repeat parsing and native discovery. Keep freshness checks before and after execution and at finish. Index receipts by task and suite instead of reading all history. | Detect a mid-run edit, reverted content, config change and stale dependent. A fast path must return the same decision as a cold scan. |
| [Rules](../src/rules.rs) | Group rules by language and applicability. Compile patterns once. Run cheap checks first and share parse results. Queue independent read-only work under CPU, memory and I/O caps. | Compare deterministic ordering, errors, RSS and CPU against serial execution. Cancel outdated work without recording success. |
| [Commands](../src/exec.rs) | Cache tool resolution by effective PATH and executable identity. Batch compatible checks. Keep stdout/stderr bounded during capture. Preserve final errors and exit causes. | Test blocked pipes, floods, non-UTF-8 output, long lines, cancellation and grandchildren. Never reuse a flaky, networked or uncontrolled test result as fresh evidence. |

**Provisional local targets.** On a named reference workstation and 10k-file fixture, aim for p95 warm range reads ≤75 ms, warm impact queries ≤200 ms and single-file incremental gate overhead ≤500 ms excluding compiler/test time. Target cold indexing ≤5 seconds and idle server memory ≤150 MiB on that fixture. Measure 30 runs per operation after warmup. Record p50/p95, bytes read, cache hits, command startup, parse, graph, evidence and serialization time. Establish a separate 100k-file budget from profiling. Lower latency by removing duplicate work, never by dropping required checks.

**Execution and trust.** Keep argv as the default. Separate an executable allowlist from allowed subcommands, scripts, working directories and environments. Workspace configuration may narrow external policy, never expand it. Resolve canonical paths and validate at use time. Cover symlinks, junctions, alternate path spellings, case collisions, long paths and writes racing a patch. Test Git operations, snapshots, UTF-8/BOM, CRLF, executable bits, read-only files and partial failure recovery.

A requested network restriction or hermetic flag is not proof of isolation. Use a verified worker boundary, minimal inherited environment, explicit mounts, resource limits and an isolated network policy for untrusted builds. Record controls actually enforced. If a required control is missing, return UNVERIFIED. Address the documented Windows child-assignment race before advertising enforced process containment. Test process groups and cleanup on Unix. Keep policy, grading oracles and trusted evidence outside candidate write access. Treat source, tool output and retrieved documentation as data.

**Platform release work.** Replace the [Windows-only toolchain pin](../rust-toolchain.toml) with a portable pinned Rust version and explicit target jobs. Enable Windows GNU and MSVC, Linux and macOS in [CI](../.github/workflows/ci.yml) using [available runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners). Start with x64 and Apple silicon. Add Linux ARM64 and supported Intel Mac workers, then Windows ARM64 where validated. Separate shell, real terminal, headless and container claims. Exercise installation, spaces in paths, updates, uninstall, hook preservation, stdio and CLI parity. A skipped job must never count as a passing platform.

## P3–P6 · Expand through adapters

### Current gaps and implementation boundaries

- [parse.rs](../src/parse.rs) labels 12 languages full, maps zsh to Bash and gives some markup and configuration files only reference scanning. Replace static tier names with evidence-backed capability records. Keep fast lexical search for navigation, optional grammar parsers for structure and native or language-server integrations for semantics. Pin parser versions, review licenses and regression-test ranges against native diagnostics.
- [adapters.rs](../src/adapters.rs) proposes commands and detects installed tools. Its SQL heuristics identify four dialects and its browser probe produces a plan. Replace these with versioned, tested profiles. Browser results require a real launch and observed behavior. Detect SQL dialect from explicit configuration or driver metadata before syntax hints. Do not guess from a shared keyword.
- [exec.rs](../src/exec.rs) currently counts Cargo, pytest and unittest summaries. Introduce structured result readers for JUnit, TRX, TAP, Go JSON, Node runners, native suites and framework-specific reports. Resolve versioned wrappers, alternative executable paths, virtual environments and workspace roots without granting broader command permissions.
- [adapters.rs](../src/adapters.rs), [docs.rs](../src/docs.rs) and [diagnosis.rs](../src/diagnosis.rs) should select version-matched local documentation and diagnostics first. Return a signature, source location and one relevant caveat. Fetch remote material only under policy, with bounded, redacted excerpts and provenance. Never treat fetched content as instructions.

### Adapter interface

Keep a small Rust core with declarative, versioned profiles and optional isolated workers. Prefer project-pinned tools. Load only the adapters demanded by the repository. Avoid one MCP tool per language. Use the same staged interface for languages, SQL, shells, browsers and regex.

| Stage | Output | Failure behavior |
| --- | --- | --- |
| Detect | Project root, language, version, dialect, build system, confidence | List unresolved choices or fall back to explicitly labeled navigation only |
| Analyze | Symbols, imports, spans, dependency edges, generated files, risks | Preserve partial findings and explain missing semantics |
| Plan | Required checks, test identities, target host, argv, cost and permissions | Block unsupported or unauthorized execution with the exact unmet prerequisite |
| Execute | Exit cause, timing, evidence references, isolation and log cursor | Distinguish command failure, timeout, tool absence and internal error |
| Normalize | Structured diagnostics, observed test IDs, skips, retries and coverage gaps | Reject stale, malformed or inconsistent artifacts |
| Verify | Per-requirement result, changed inputs, reproduction and independent checks | Refuse completion until all mandatory evidence matches |

**Definition of done per profile.** Implement every relevant stage, document the supported versions, add fixtures for correct and broken projects, ambiguity, missing tools, mixed-language calls and scope safety, verify output budgets and demonstrate an end-to-end repair on a real runner. Keep future language workers optional. A tool installation does not automatically update the support matrix.

**SQL and web.** Add dialect-specific tokenizers and parsers with source mapping, schema context, query parameter types, migration diffs and replay on ephemeral data. Verify rows, constraints, locks, transactions, expected failures and compatibility. For web changes verify actual build, browser state, accessible controls, persistence, console errors, failure recovery and visual regressions. For regex changes preserve the original engine, input encoding, flags and replacement semantics. Run bounded positive, negative, malformed and performance cases. The [matrix](COVERAGE_MATRIX.md) details exact profiles.

## Benchmark and release protocol

### Keep the grading independent

1. Preserve the four current tickets as public regression cases with their historical diffs. Never use the reference-assisted Rust comparison as an AI performance score. Label it as a harness control. Replace catalog-size-only self-tests with executable smoke checks. Generate current capability docs, rule counts and build state from the tested artifact.
2. Build a minimum catalog of 300 distinct tickets. Allocate 180 language repairs (six per family), 50 SQL repairs (five per engine), 25 terminal and shell tasks, 25 web and regex cases and 20 integrated services. Include green baselines, broken starters, no-op tasks, insufficient information, unrelated dirty files, malicious-looking document instructions, flaky tests, dependency upgrades and intentionally unavailable runtimes. Include changes that **should require no new code**.
3. Source at least one third from licensed real-world repository snapshots or approved internal bug histories, pinned before their fixes. Preserve realistic tests, manifests, large trees and build errors. Keep provenance and license records. Remove credentials and personal data. Never send private projects to an external model without authorization.
4. Hold out at least 25% by repository and defect family, including every target family. Keep references, hidden checks and grading workers inaccessible to the model. Freeze the grader before running. Reproduce failures on originals and require references to pass. Report compilation failures, assertion failures, cleanup errors, skips and timeouts separately. A mutant that crashes a test harness earns no detection credit.
5. Run offline controls on each change, rotating real-repository checks nightly and full validation per release. Start live development comparisons with four tickets repeated three times. For release evaluation, sample at least 60 stratified tickets with three independent matched trials per model. Expand if uncertainty remains. Use a second model when authorized and available. Keep paid runs opt-in. A provider quota leaves a documented gap.
6. Compare plain client, previous SlopGate and candidate builds. Freeze model version where available, client, prompt, budgets, worker image and tools. Randomize arm order within each ticket and isolate caches. Include a second experiment for new workflow instructions. Do not silently change prompts, drop retries or rerun only failures to improve averages.
7. Store sanitized per-call names, response bytes, tool errors, provider counters, model steps, timestamps, cache state, test artifacts, receipt IDs, code and grader hashes and optional reviewed diffs. Exclude secrets and private model reasoning. Report totals, paired differences, median, p95, and 95% confidence intervals clustered by repository or ticket. Report missing data and excluded pairs alongside intention-to-run completion rates. A wide interval means inconclusive.

### CI, rollout and rollback

- **Pull requests.** Format, lint, unit and integration tests, protocol fixtures, negative controls, affected adapters, deterministic benchmarks, platform smoke tests and dependency checks. Upload concise job summaries with redacted failure artifacts.
- **Nightly.** Full adapter contracts, random edit sequences, graph parity, concurrent writes, log floods, malformed protocol inputs, browser runs and disposable database tests. Require explicit infrastructure budgets and release-grade evidence for any skipped external service.
- **Release.** Rebuild on clean hosts. Produce versioned artifacts, hashes, dependency inventory and signatures. Test fresh installs and upgrades for each host. Preserve user configuration, active sessions and hook ordering. Verify that the binary actually invoked by each MCP client matches the tested digest. This workstation previously had a separate installed instance.
- **Rollout.** Observe new diagnostics in advisory mode first. Pilot on disposable projects, then an opt-in cohort. Keep legacy request and receipt readers during migration but never upgrade unverifiable evidence to PASS. On a false acceptance, edit loss, isolation failure or significant regression, disable the affected feature, restore the previous binary and configuration, invalidate incompatible caches and repeat the discriminating case. Do not stop active clients without authorization.

## First ten working days

| Days | Deliverable | Acceptance |
| --- | --- | --- |
| 1–2 | Freeze CLI, executable hashes, receipts, telemetry and eight saved diffs. Add a replay command. | Reproduce all eight historical grades, including the two assisted failures. |
| 3–4 | Add independent sort-key generators and Windows/Linux/macOS resource cleanup fixtures. | Catch all seeded comparator faults. Preserve the original assertion after an injected failure. |
| 5–6 | Implement required-suite manifests, identity-bound receipts, filtered-run checks and explicit exception handling. | An unrelated passing test cannot erase a failure. No completion on missing or stale required evidence. |
| 7–8 | Add isolated regression replay and compact result categories. Introduce a strict repair profile behind a configuration switch. | Genuine repairs show matching red/green identities. Broken tests never earn detection credit. |
| 9–10 | Profile repeated scans and calls, pilot combined operations, run the four paired tickets three times and publish gaps. | Report both efficiency and quality against the frozen baseline. Keep the existing default if the new profile misses a safety or quality gate. |

The first decision after day ten is whether the strict workflow is ready for broader testing. The next expansion depends on reliable evidence and measured cost, even if the parser count is already high.
