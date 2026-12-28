# SlopGate evidence · 18 December 2026

The Windows x64 candidate is `d866368c0b632e04c834afaabaef8bb187517242fdc4dc19442aad70fccf0ae7`. The comparison executable is `aad51c96ccc6969589cb5d69a611b8a9b72fe20c97799f231c597e5a87ffd1b0`. The two OpenCode runs used earlier development builds and are listed separately below.

## Automatic selection

The [Clang comparison](diagnostics.json) checked three translation units that included the same header with two errors. Grouping reduced the rendered response from 409 to 243 bytes. Both versions retained all six errors in a 354-byte stderr excerpt retrieved through the returned log ID. This measures one repeated-error pattern.

The [event comparison](events.json) uses the immediately preceding release with SHA-256 `b7c2e9e39a339ce050b7722339eaa9dfec28ceee38fc50b695c922d9113da91b`. Four independent 1,001-file repositories ran in previous, current, current, previous order. Each required 30 correct warm results plus correct results after a same-size edit with preserved timestamp, two branch switches, rename, delete and a 1,000-file write burst. The two previous medians were 38.793 and 37.198 ms and the current medians were 0.979 and 1.050 ms. These local results overlap other validation jobs. Cold calls took 178 to 197 ms across both versions. No actual OS queue overflow was confirmed.

[Project and native replay checks](automation.json) ran against the release server over stdio. Each of Node, Go, Cargo and Java ran a failing regression, a successful repair with two reproductions and a weakened test that had to remain unverified. The [Node negative controls](negatives.json) also require rejection of skipped tests, setup exceptions, changed identities and different failing cases between original runs. The Java fixture uses a single source-file TAP test. The project check covers conflicting manifests, stale edits, on-demand specialist discovery, interrupted edit recovery and lockfile invalidation after a fresh connection.

[Compiler controls](compilers.json) ran Clang with configured C++ flags, an incorrect macro value and an incorrect language. TypeScript checked the same input under both strict and relaxed null checking. Both intentional C/C++ failures and the strict TypeScript failure were required.

[Two additional offline tickets](fresh.json) exercise retry delay limits and query canonicalization. Each includes hidden cases, two mutations and five misleading submissions. No live model score was recorded for these tickets.

OpenCode CLI 1.19.6 identified itself as `opencode` during initialization and connected locally with no presentation settings. [Nine protocol checks and four offline repair controls](automatic.json) exercised automatic discovery and output. The harness uses the observed OpenCode name and version for the four reference repairs. Each completed in three calls and passed independent grading. Other client names were simulated. No provider or live model participated in these checks.

## Fixed client workload

[72 runs](client.json) cover four Python services, six modes and three repetitions in seeded shuffled order. A persistent stdio process handles discovery through acceptance for each repair. All 72 completed, passed the public and independent checks, and detected the seeded defects. The controller supplies the same known edits. No model made decisions here. These totals measure the local protocol and include server startup. They exclude the independent grading time.

| Mode · 12 repairs each | Calls | Discovery bytes | Request bytes | Reply bytes | Text within replies | Seconds |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Previous executable | 84 | 65,640 | 32,130 | 68,430 | 17,403 | 6.92 |
| Current, separate calls | 84 | 86,868 | 32,130 | 66,126 | 15,915 | 7.43 |
| Compact, batched | 36 | 58,776 | 24,690 | 53,214 | 12,543 | 7.80 |
| Compact, batched text only | 36 | 58,776 | 24,690 | 20,004 | 12,543 | 7.70 |
| Strict Python repair | 36 | 29,952 | 24,390 | 54,150 | 12,543 | 13.72 |
| Strict Python repair, text only | 36 | 29,952 | 24,390 | 20,004 | 12,543 | 13.93 |

Calls exclude one discovery exchange per repair. Request and reply totals exclude discovery. Text is the UTF-8 content field already included in replies. The text-only controller reads hashes from the rendered messages and checks the final ID against the local ledger. Strict mode reruns each test selection against the original twice plus applicable mutants. Ordinary batching skips those extra checks. Compared with the previous executable, the text-only grouped paths used 57% fewer calls and 70.8% fewer reply bytes. Rendered text fell by 27.9%. The default tool catalog grew. Timings are local observations with substantial extra work in strict mode. These figures cannot establish lower model token consumption.

An [earlier build and harness attempt](client-initial.json) retains all 24 text-only harness failures. The parser compared a quoted receipt ID to an unquoted one. The corrected run parses the JSON ID, checks it against acceptance and checks the number of red receipts. No failed attempt was converted to a pass. [Small-call measurements](small-calls.json) separately compare one range and five timed Python version calls after warmup.

The preceding release in the event comparison already supported batching. Against that release, this run used the same 36 calls and 20,004 reply bytes across 12 grouped text repairs. Compact discovery grew from 4,822 to 4,898 bytes per initialization. The four-repair o200k_base sample used 4,372 tool-definition tokens, up from 4,296. Rendered text used 1,342 tokens, up from 1,341. Task IDs and timings can change token counts. The fixed workflow shows no further token or turn reduction against that release.

## Local tokenizer measurements

A [separate 24-run pass](token-fields.json) used the same four repairs and six modes. All passed. Each column totals four repairs. We counted the tool array once per repair and the compact argument JSON and rendered text once per exchange. Structured results are separate because the client may ignore them. No prompt, conversation replay, message wrapping, caching or generated answer is included. These encodings are measurement tools. The provider's tokenizer and client behavior may differ.

| cl100k_base | Tool definitions | Arguments | Rendered text | Structured data |
| --- | ---: | ---: | ---: | ---: |
| Previous executable | 4,432 | 1,710 | 1,902 | 3,758 |
| Current, separate calls | 6,004 | 1,710 | 1,720 | 3,607 |
| Compact, batched | 4,056 | 1,702 | 1,330 | 3,713 |
| Compact, batched text only | 4,056 | 1,702 | 1,322 | 0 |
| Strict Python repair | 2,004 | 1,698 | 1,323 | 3,792 |
| Strict Python repair, text only | 2,004 | 1,698 | 1,324 | 0 |

| o200k_base | Tool definitions | Arguments | Rendered text | Structured data |
| --- | ---: | ---: | ---: | ---: |
| Previous executable | 4,720 | 1,768 | 1,905 | 3,788 |
| Current, separate calls | 6,428 | 1,768 | 1,751 | 3,670 |
| Compact, batched | 4,372 | 1,760 | 1,354 | 3,782 |
| Compact, batched text only | 4,372 | 1,760 | 1,342 | 0 |
| Strict Python repair | 2,176 | 1,747 | 1,347 | 3,868 |
| Strict Python repair, text only | 2,176 | 1,747 | 1,348 | 0 |

Compact batching in text-only mode reduced rendered tokens by 30.5% with cl100k_base and 29.6% with o200k_base. A text-only response also removes structured data from the wire. Whether that saves model tokens depends on which fields the client sends.

## Integrity and controls

- [Offline controls](controls.json) passed four of four. Hidden assertions reproduced the four original defects and detected all nine individual mutants. The gate and independent grader rejected 20 bad submissions covering empty, skipped, always failing, constant and disconnected tests.
- [General workflow](workflow.json) and [Python profile](profile.json) each completed four reference-assisted repairs in three MCP calls apiece. The harness requires the red assertion, two reproductions with the final tests, successful green run, acceptance and independent grade. Separate [pytest evidence](native.json) rejects a runtime exception on the old implementation.
- [Replay](replay.json) attempted 43 earlier synthetic submissions. All 38 usable diffs reproduced their original independent checks. The current gate accepted 33 independently valid repairs and withheld acceptance for five weak submissions. Five lacked usable completed diffs. These known cases were used for development. The same gate has not been evaluated on a fresh live holdout.
- The [source catalog](corpus.json) pins [SWE-bench Multilingual](https://huggingface.co/datasets/SWE-bench/SWE-bench_Multilingual) at `846e647b9f33c0b51b739d005d13d85493c9af09`. There are 300 issues across 41 repositories. Of 216 development issues, 214 passed a reference-hunk edit, byte comparison and stale retry test. Two had no eligible code span. The 84 issues in separate holdout repositories were excluded from these controls. No downloaded project code was executed and no upstream issue resolution is claimed.

### Complete-file comparison against Git

The [expanded check](source-parity.json) matched Git on all 214 eligible development files, including 105 with multiple hunks. It applied 435 hunks through separate guarded MCP calls. The original and edited files parsed cleanly in 193 cases. All 193 produced a line-one diagnostic after the harness inserted invalid tokens. Twenty-one files had diagnostics on both versions, including eleven headers, nine C files and one JavaScript file. The two tickets without an eligible file remain unverified as well. No compiler or build context was used here.

The [previous parser run](source-before.json) classified all eleven shared headers as C and produced 15,315 syntax issues across their original snapshots. Content-based selection classified all eleven as C++ and produced 1,455 issues. Both runs used the same fixture and matching file hashes. All eleven files still need review. This is one project's header family and a lower issue count does not prove a lower false-positive rate.

### Process cleanup

An [earlier all-features Rust run](rust.json) before the host tool discovery update overlapped language, database and replay jobs. It passed 100 tests and failed one. The process-tree test hit its eight-second timeout without a grandchild PID, leaving cleanup unproven in that attempt. A separate full rerun kept the original timeout and assertions. All 108 passed, including transitive dependency selection and rapid file-change tests. [Three additional release tests](tree.json) observed both descendants alive before the three-second MCP timeout, required an UNVERIFIED command receipt and confirmed that both processes stopped. The timer for ready_ms starts before server launch, whereas duration_ms measures command execution only. The cause of the first missing PID remains uncertain.

## Runtime coverage

[Main run](native.json) recorded 135 PASS and 17 UNVERIFIED. The [disposable service run](services.json) recorded ten PASS on the same binary and fixture hash. The [ledger](ledger.json) combines unique area and case pairs, replacing missing service evidence only when native results exist. PostgreSQL in PGlite is tracked separately from PostgreSQL 19.0. The combined result is 141 PASS and 15 UNVERIFIED across 156 distinct checks. A worker pass has only the scope of its fixture.

No native worker verified Swift, Nix, VBA, MATLAB or Objective-C. Two compact Groovy and VBA inputs still have grammar limitations. SQL Server, Oracle, BigQuery and Snowflake lack approved runtime evidence. Zsh and fish each lack two shell checks. Missing worker rows remain visible. See [implementation status](../../IMPLEMENTATION_STATUS.md) for release limits.

## Local performance

[Paired navigation](navigation.json) ran the previous, current, current and previous binaries on separate 1,000-file trees. Each process warmed up with one range read, then returned 30 single-line reads. All 120 had to match the file path, line range, exact text and full-file SHA-256 digest. Across 60 timed reads per binary, median latency dropped from 24.665 ms to 0.326 ms and p95 from 41.124 ms to 0.406 ms. The requests ran on a local persistent connection after an impact call. This measures a narrow operation, excluding model time.

The original latency harness stopped at a missed dependency on the previous build. The paired follow-up measured range reads separately. Both original runs missed both the relative and absolute Python imports. Both candidate runs found both references and removed them from the impact result after editing the importers. No speed comparison is credited for impact. Reproduce with `python tests/navigation.py --previous OLD --binary NEW --out target/navigation-new.json`.

[Persistent stdio](latency.json) on Windows 11 AMD64 with 16 logical processors, 10,000 generated Python files and 30 warm samples per operation. The first impact request took 5.25 s against a 5 s goal. Resident memory after the run was 58.70 MiB. Range p50/p95 was 0.239/0.265 ms, impact 2.87/3.44 ms and scoped static verification with a changed file 274.42/318.30 ms. The last measurement excludes compilers and tests and cannot authorize completion.

[Scale parity](scale.json) used separate server processes and compared reply data and cache digests. It checked a same-size edit with restored timestamp, a rename and a corrupt-cache rebuild. Timings are single observations on generated files and can vary with filesystem and background activity.

| Files | Cold map s | Warm map s | Changed s | Rename s | Rebuild s |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 | 1.093 | 0.043 | 0.091 | 0.070 | 0.085 |
| 10,000 | 5.260 | 0.225 | 0.311 | 0.319 | 0.278 |
| 100,000 | 48.058 | 2.051 | 2.418 | 2.438 | 2.313 |

## Local OpenCode comparison

The [command-aware candidate](../pilot/retest/README.md) has separate live results and its own validation ledger. The measurements below remain tied to the earlier executable.

The [Qwen 4 HumanEval pilot](../pilot/README.md) covers this binary with four optional tools and a separate two-tool editing configuration. Both assisted configurations recorded timeouts and higher token counts.

## Live OpenCode experiments on earlier builds

OpenCode 1.19.6 ran `opencode/iceman-free` in temporary projects. The free provider limit interrupted both experiments. No paid substitute was used. Totals here include quality failures inside complete matched groups. The reports retain separate all-attempt and missing-trial counts.

| Matched arm | Strict passes | Seconds | Model steps | Calls / errors | Tool bytes | Input / output tokens |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| [MCP build 4396c79](paired.json) | 7/7 | 615.98 | 66 | 85 / 17 | 20,207 | 105,365 / 9,457 |
| Plain in same groups | 6/7 | 613.90 | 57 | 86 / 14 | 30,760 | 53,690 / 8,399 |
| Previous release | 6/7 | 769.74 | 80 | 97 / 19 | 24,629 | 97,874 / 11,911 |
| [Grouped build f9f850c](grouped.json) | 2/3 | 566.03 | 47 | 52 / 18 | 19,284 | 55,880 / 9,485 |
| Plain in grouped comparison | 3/3 | 315.34 | 25 | 38 / 9 | 11,715 | 31,930 / 4,086 |

The first experiment attempted 26 of 36 planned runs. Including timeouts and incomplete attempts, the MCP arm took 1,217.10 s for seven strict successes in nine attempts. Plain took 743.40 s for six in nine and the previous release took 871.43 s for seven in eight. Two MCP timeouts and one plain provider limit were recorded. The grouped experiment attempted nine of 24 runs. Grouped took 874.17 s for two successes in five attempts, including one timeout and one limit. Plain took 394.95 s for four in four. Missing provider counters stay unknown. Comparisons contain few repeated tickets and are vulnerable to selection effects. Higher input and step counts are unresolved. The final six-tool profile has only offline evidence.

## Reproduction

The [quick check](quick.json) and [eight-stage offline validation](validation.json) passed. Use the [client benchmark instructions](../../../tests/live/README.md) and [worker instructions](../../../tests/matrix/README.md). Run `python tests/verify_evidence.py --binary target/release/slopgate.exe` to recheck the ledger and the artifact hashes. Run `python tests/test_evidence.py` to check 25 cases of altered or missing evidence on temporary copies. The [installer test](install.json) used a temporary destination and active server. [Self-test](self-test.json) is a small executable smoke check. Neither is a production sign-off.
