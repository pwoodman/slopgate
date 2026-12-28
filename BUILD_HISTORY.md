# Archived build reports

## Review and recovery in 1.3.0-rc.1

The [review report](docs/benchmarks/review/README.md) records the paired latency
measurements and review changes for executable prefix `0338ba125f55`. Reproduce
the previous bundle using its matching source snapshot.

## Independent checks in 1.2.0-rc.1

The [specialist report](docs/benchmarks/specialists/README.md) records the original
60-submission acceptance trial. Executable prefix was `88777e3b9b66`.
Use the matching historical source snapshot for older packaging commands.

## Project assistance candidate


SlopGate 1.1.0-rc.1 is an unsigned private Windows x64 candidate. Its executable
SHA-256 is `c45874f3c6e9b46310ffb2288d96b7d2db26ed8e527c83956431b57a77f57e0b`.

Read the [feature guide and test results](docs/benchmarks/project/README.md).
Use [the ledger](docs/benchmarks/project/ledger.json) with
`python install/bundle.py --project`. Verify the resulting archive with
`python tests/bundle_smoke.py dist/slopgate-windows-x64-c45874f3c6e9.zip`.
Use `python install/source_bundle.py` for the matching source archive.


## Compatibility candidate, 20 December 2026

Use the [compatibility ledger and results](docs/benchmarks/compatibility/README.md)
and package with `python install/bundle.py --compatibility`. The previous private
Windows build starts with SHA-256 `8ab7b254a1a0`. It can accept incomplete
repairs when the supplied tests cover only one example. Keep an independently
maintained acceptance suite in the required checks.

## Quality candidate (historical)

See the [assisted quality trial](docs/benchmarks/quality/README.md) for both passes and the final executable evidence. Use the quality ledger when packaging.

## Automatic launcher candidate (historical)

The [current report](docs/benchmarks/routing/README.md) records the new launcher trial and the prior false-pass controls. Use the routing ledger for this build.

## Repair candidate (historical)

See the [paired repair report](docs/benchmarks/repairs/README.md) and [implementation limits](docs/PRIORITIES.md). Use the repair ledger for packaging. Earlier results below apply to earlier binaries.

## Compact editing candidate (historical)

The [latest comparison](docs/benchmarks/pilot/compact/README.md) uses four paired experiments. All 111 Rust tests, 19 Python tests, eight release checks, nine client negotiation checks and three process-tree checks passed. The first attempt to calibrate the fresh sample stopped on a missing prompt helper in the grader. The correction passed all reference and stub checks before the first live attempt on that sample. [Nine ranked improvements](docs/PRIORITIES.md) remain proposals.

## Command-aware candidate

See the [Qwen retest](docs/benchmarks/pilot/retest/README.md) for the live measurements and [release checks](docs/benchmarks/pilot/retest/validation.json). Rust formatting and Clippy passed. An initial debug process-tree test timed out before recording its child. The revised test checks startup separately and observes the grandchild alive before requiring it to stop. The full rerun passed all 110 tests. Three independent release timeouts each observed both descendants start and stop. All eight local validation stages, nine client checks and four reference-assisted repairs passed.

## Earlier release

18 December 2026. Local Windows 11 x64 candidate using Rust 1.100.1 GNU. The release was built with Windows junction and read-only regression tests in the workspace.

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | PASS |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | PASS |
| `cargo test --locked --workspace --all-features --no-fail-fast` | 108 passed on the isolated rerun. 75 library, 2 dependency and navigation, 4 coverage, 11 gates and 16 workflow. The Windows link check exercised a real junction. File symlink creation requires a privilege unavailable here. |
| Python benchmark and evidence invariants | 7 benchmark tests and 25 evidence controls passed |
| Local validation | Quick and eight-stage suites passed |
| Installer lifecycle in a temporary project | 7 checks passed including active-client preservation |
| Conformance workers | 141 passed, 15 unverified, 0 failed after merging native services by profile |
| Offline quality checks | Four positive tickets, 9/9 mutations detected, 20/20 weak submissions rejected |
| Archived submission replay | 38 usable diffs matched independent grading, five incomplete |
| Performance checks | 1k, 10k, 100k parity passed. See the measured cold and warm results in the evidence report. |
| File edits | Git parity for 435 hunks across 214 real snapshots. 193 clean parser pairs rejected a malformed control. 21 pairs still had diagnostics. |
| Process cleanup | One missing grandchild PID under load. The unchanged timeout test passed in isolation, as did three release MCP checks. |
| Automatic selection | OpenCode 1.19.6 connected. Nine negotiation and four reference repair checks passed. |
| New checks | Project discovery, recovery and memory, four native regression replays, two compiler comparisons and two additional offline benchmark tickets. |
| Live provider | [Local Qwen 4](docs/benchmarks/pilot/README.md) completed 12/12 plain, 10/12 with optional MCP and 7/12 with MCP-only editing. Earlier free-provider runs hit quota. |

The 65,385,361-byte executable has SHA-256 `d866368c0b632e04c834afaabaef8bb187517242fdc4dc19442aad70fccf0ae7`. The workspace executable is separate from the pre-existing installed client. No global binary, server configuration or user PATH was changed for rollout.

The private Windows archive is `dist/slopgate-windows-x64-d866368c0b63.zip`. Verify the adjacent SHA-256 file and review missing dependency notices before wider use. Run `python tests/validate.py --out target/check-new` for the offline suite. Use a fresh directory for each attempt.

See [the evidence report](docs/benchmarks/implementation/README.md), [implementation status](docs/IMPLEMENTATION_STATUS.md), [build and configuration instructions](README.md), [local worker setup](tests/matrix/README.md) and [CI definitions](.github/workflows/ci.yml). No hosted CI result, signed release, complete license review or independent sandbox qualification is claimed.

## Benchmark results for the earlier quality build

**Local Qwen 4 passed all eight custom Python repairs in one complete run with SlopGate.** Every fix passed public and hidden checks. All eight regression suites failed on the original bugs, passed on the reference fixes and caught every seeded fault. The [quality report](docs/benchmarks/quality/README.md) preserves three full runs and all [final submissions](docs/benchmarks/quality/quality.json).

| Same eight tickets | First build | Second build | Final build |
| --- | ---: | ---: | ---: |
| Correct completed repairs | 6/8 | 7/8 | 8/8 |
| Strict passes with local acceptance | 5/8 | 7/8 | 8/8 |
| Eligible fault detections | 14/19 | 18/19 | 19/19 |
| Model steps | 91 | 85 | 67 |
| Input tokens | 63,846 | 60,963 | 59,140 |
| Output tokens | 17,754 | 17,169 | 15,552 |
| Tool output and error bytes | 44,149 | 38,820 | 30,501 |
| Wall seconds including setup and grading | 537.67 | 530.09 | 422.94 |

These tasks informed development. The final score is one run on familiar tickets using OpenCode 1.19.6 and local qwen4-35b-a3b on Windows. It cannot predict success on other repositories or models. The [earlier paired comparison](docs/benchmarks/routing/README.md) recorded 2/8 strict passes for plain OpenCode and 4/8 for the previous launcher. The three runs above tested SlopGate only.

On [12 standalone HumanEval tasks](docs/benchmarks/routing/standalone.json), both arms passed 12/12 in 37 model steps. The automatic launcher selected native OpenCode without injecting any MCP tools. Client configurations matched. Input was 42,569 tokens automatic and 42,581 plain. This measures the cost of automatic routing on small tasks.

For historical results see the [dedicated repair profile](docs/benchmarks/repairs/README.md) and [direct single-file editing](docs/benchmarks/pilot/compact/README.md). Those runs restricted the available tools differently.

## Historical measurements from 16 December 2026

Three different questions, three different measurements. They are not added together.

### 1. Reference-assisted harness with no model

The gate arm was given the answer. This historical comparison cannot measure any improvement in AI coding ability.

Command that produced this file: the installed `slopgate.exe`, `benchmark --compare`. Solver `diagnose-or-blind`. Model null. Host token telemetry UNVERIFIED. Token counts are `chars/4` of the payload, not a provider invoice.

| | Without the gate | With the gate |
| --- | ---: | ---: |
| Passed | 50 / 224 | 224 / 224 |
| Wall clock | 381.6 s | 209.4 s |
| Harness turns | 1,518 | 896 |
| Tokens in | 134,583 | 46,037 |
| Tokens out | 280,612 | 152,558 |

The whole run was 591.2 s, 2,414 turns, 180,620 tokens in, 433,170 tokens out. Suite status PASS because it follows the gate arm. The 50 without-gate passes are the 20 easy tasks and the 30 medium tasks. Every harder task failed without the gate and passed with it, because only the gate arm received the reference.

Per tier. Duration, turns, and tokens on these rows are the two arms added together. Pass counts are split.

| Tier | Tasks | Without | With | Both arms, ms | Turns | Tokens in | Tokens out |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Easy | 20 | 20 | 20 | 5,778 | 200 | 14,352 | 32,938 |
| Medium | 30 | 30 | 30 | 48,383 | 300 | 22,672 | 51,333 |
| Hard | 30 | 0 | 30 | 41,326 | 330 | 22,464 | 54,701 |
| Difficult | 40 | 0 | 40 | 102,506 | 440 | 33,648 | 81,117 |
| Extreme | 40 | 0 | 40 | 105,803 | 440 | 33,128 | 79,354 |
| Brutal | 64 | 0 | 64 | 287,204 | 704 | 54,356 | 133,727 |

Per language. Milliseconds are split by arm.

| Language | Tasks | Without | With | Without, ms | With, ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| C# | 26 | 2 | 26 | 132,796 | 67,960 |
| Go | 31 | 3 | 31 | 124,194 | 49,480 |
| HTML | 2 | 2 | 2 | 201 | 404 |
| Java | 30 | 2 | 30 | 29,279 | 18,945 |
| JavaScript | 16 | 16 | 16 | 1,680 | 3,256 |
| Python | 76 | 22 | 76 | 5,684 | 14,648 |
| Rust | 31 | 3 | 31 | 87,667 | 52,671 |
| SQL | 12 | 0 | 12 | 145 | 1,990 |

Easy tasks and JavaScript are faster without the gate. The gate costs a fixed four calls. The saving shows up where a blind rewrite compiles a wrong file twice.

### 2. Planted repository, answer withheld

1,007 generated files plus four planted secrets, indexed as 1,011 files. Dependencies name `src/area00/price.py` from a PowerShell script, a YAML job, and `package.json`. The checker is not given those paths. `gold_given_to_checker` is false.

The first measurement missed the secrets that were not Rust, and it found none of the dependents. After the language and mention-graph fix, the same tree was measured again on 16 December 2026 in 18.9 s.

| | Before the fix | After the fix |
| --- | --- | --- |
| Secrets found | 1 / 4, only `src/area00/legacy.rs` | 4 / 4 |
| Dependents found | 0 / 3 | 3 / 3 |
| Healthy-file secret hits | 0 | 0 |
| Verify | FAIL, 2 blocking | FAIL, 5 blocking |
| Finding list truncated | no | no |

FAIL is the correct receipt. The secrets are still in the tree. The four shown findings are the secrets, one per file, with the fix “Read the secret from the environment or a secret store.” This is the measurement that can catch us cheating: the locations were not in the prompt.

### 3. Language graders

Thirty-seven small programs, each with a broken starter and a fixed source. Every starter failed. Every fixed source passed. 17.2 s. Three tasks each in C, C++, TypeScript, PowerShell, cmd, Git Bash, Perl, Lua, and PHP. Two tasks each in JSON, YAML, TOML, env, and HTML. TypeScript includes a real `tsc` error. Git Bash is not a Linux result. This checks the graders. It does not ask a model to write the fix.

Four of those tasks also went through both harness arms: `ps01`, `html01`, `c01`, and `json01`. The gate passed on each.

### 4. Saved SciCode slice

Four model files already on disk, regraded on the first sub-step only.

| Problem | Tests |
| --- | ---: |
| 1 | 3 / 3 |
| 3 | 3 / 3 |
| 4 | 3 / 3 |
| 6 | 4 / 4 |
| Total | 13 / 13 |

## Repeating the historical comparison

The repeatable run is the catalog this machine can grade, both arms, then the planted repository.

```text
slopgate --json benchmark --compare
```

That command grades the 224-task catalog and the 37 language tasks, then builds the 1,007-file repository and checks secret and dependency recall. The paired table above is the installed binary’s 224-task run. The yard numbers are from the separate measurement the same day. The four SciCode files can be regraded with `python fixtures/benchmark/external_status.py`.

Terminal-Bench, Bug Hunt, SWE-bench, CursorBench, FrontierSWE, DeepSWE, and SWE-Marathon are not part of this run. This machine cannot execute them.

## Historical workstation state on 16 December

Windows only for this release. Rust is `stable-x86_64-pc-windows-gnu` because `link.exe` is not installed. Put WinLibs `mingw64\bin` ahead of LLVM-MinGW on `PATH` before building.

Historical installed binary: `%LOCALAPPDATA%\slopgate\slopgate.exe`, 3,764,224 bytes, SHA-256 `6C5A7E4B97F08A3754DFAD568DDA0021E5DBE2B04C3854148DF15FA25F887799`, built 16 December 2026.

Graders this machine can run: Python, Node, TypeScript, Go, Rust, Java, C#, C, C++, PowerShell, cmd, Git Bash, Git Perl, Lua, and PHP. Ruby, Docker, and `cargo-audit` are not installed. Linux and macOS are not claimed.
