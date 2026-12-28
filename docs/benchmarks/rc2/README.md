# SlopGate 1.4.0-rc.2 on Windows x64

The [ledger](ledger.json) pins the client, installer, source, test configuration, reports and executable. The build used Rust 1.100.1 and MSVC. Its SHA-256 is `44edb0c3486e147c6d84e03bf90b68ed860de0e42769365c9e910470bb5b8952`. This is an unsigned private candidate. [The earlier measurements](../performance-20261224/README.md) used RC1 executable `99dc296096b2`.

## Staging and file integrity

| Project location | Files | RC1 patch | RC2 patch | RC2 copy | RC2 test runs | RC2 post-save check |
|---|---:|---:|---:|---:|---:|---:|
| Workspace | 2 | 1.46 s | 1.06 s | 84 ms | 928 ms | 381 ms |
| Workspace | 100 | 18.75 s | 1.45 s | 300 ms | 922 ms | 389 ms |
| Workspace | 1,000 | Timed out at 120 s | 4.99 s | 1976 ms | 1062 ms | 414 ms |
| Windows temp | 2 | 0.83 s | 0.68 s | 12 ms | 651 ms | 267 ms |
| Windows temp | 100 | 1.39 s | 1.29 s | 303 ms | 746 ms | 287 ms |
| Windows temp | 1,000 | 7.78 s | 5.05 s | 3011 ms | 729 ms | 347 ms |

Each row uses two Python unittest cases, one warmup and five timed attempts in a persistent server. The test alternates which drive goes first across sizes. The patch includes baseline reproduction, two candidate checks and saving. Copy and runner columns show medians of sums across those three trials. Other work includes input capture, snapshots and cleanup. The final check is separate. [Workspace samples](staging.json) and [temp samples](system-temp.json) include individual timings.

The workspace target was below 3 seconds at 100 files and below 15 seconds at 1,000. At 100 files the median fell by 92.3%. The previous 1,000-file run timed out, so its exact speedup is unknown. These are single-host observations under variable background load.

Private test copies now use exclusive creation and ordinary writes. User edits and evidence records retain durable atomic writes. Reconstructible cache entries use atomic replacement without a per-file disk flush. Regression checks cover cancellation during execution, conflicting edits, stale pins, partial improvements, failed tests and the 4,096-file limit. Staging still has a 64 MiB limit. Use trusted projects and commands, or require the supported isolated runner.

## Cache and navigation

| Files | Shards | Bytes | Cold map | Warm map | Damaged shard | Damaged manifest |
|---:|---:|---:|---:|---:|---:|---:|
| 300 | 2 | 179,326 | 0.97 s | 0.04 s | 0.05 s | 0.04 s |
| 10,000 | 40 | 5,972,810 | 6.62 s | 0.39 s | 0.32 s | 0.30 s |
| 100,000 | 160 | 59,710,970 | 76.65 s | 3.50 s | 3.60 s | 3.92 s |

[Cache parity](scale.json) checks the active v3 manifest and every referenced shard. Same-length edits with a restored modification time, renames and both corruption paths must give the expected snapshots. The normal CI job now includes a 300-file case and a staged repair. The extended job retains larger checks. The 100,000-file check ran alongside other work and is primarily a parity check. Other operating systems still require their own CI runs.

| Persistent server, 10,000 files | Earlier RC1 runs | RC2 |
|---|---:|---:|
| Cold impact | 7.25–7.75 s | 7.13 s |
| Warm impact p95 | 4.99–6.43 ms | 5.18 ms |
| One-line read p95 | 0.60–0.70 ms | 0.70 ms |
| Partial static verification p95 | 605–710 ms | 474 ms |
| Idle working set | 62 MiB | 62.5 MiB |

[Navigation](latency.json) measures 25 warm requests per operation and checks dependency invalidation. Partial verification fell to 474 ms at p95. Cold startup was slightly faster and warm measurements were close to the earlier range. Partial verification covers 250 files after an edit. It runs no project tests. [Discovery](discovery.json) uses initialized clients. OpenCode fell from 12,295 to 10,062 bytes and Codex from 13,168 to 10,935. OpenCode's patch entry fell from 5,619 to 3,386 bytes. Wire sizes do not establish model token savings.

## Repair decisions

The [scoped guide](../../SCOPED_REPAIR.md) explains the optional launcher, small-context mode, approval, retries, and test configuration. The plugin coalesces duplicate requests and reports competing requests without charging another edit. A saved version and all pinned inputs must match before a verified status is current. [An end-to-end control](retry.json) used the real OpenCode client and scripted local replies. The first reply claimed completion without a tool call. With retry enabled the second session explicitly approved the current proposal and verified the save.

[Archived stateful replays](interactions.json) ran in a WASI guest using the matching Python helper. Both previously incorrect edits failed interaction checks, with four failures for the buffer and three for the meter. The correct saved claim-desk repair passed. All three reference implementations passed. These checks measure detection. Automatic guard swaps require an unambiguous public failure and explicit selection.

### Paired local pilot

| Arm | Correct files | Wrong saves | Unchanged | Interrupted | Correct among uninterrupted | Median | p95 | Seconds per correct | Uncached tokens per correct |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Native with public tests | 0/4 | 0 | 4 | 1 | 0/3 | 22.98 s | 120.25 s | n/a | n/a |
| Staged with public tests | 4/4 | 0 | 0 | 0 | 4/4 | 25.04 s | 66.86 s | 33.48 s | 1,160.5 |

[Eight sessions](local.json) compared four short integer tasks on local Qwen3 0.6B through OpenCode 2. Both arms had the same prompt, public test access, 8,192-token window, 384-token output cap, temperature zero, seed 17 and an eight-step tool limit. Automatic compaction was off. Order alternated, with a fresh profile per task and arm. The native arm could call a fixed public checker. Staged edits ran it automatically. A bounded evaluator interpreted arithmetic expressions without importing the submitted module. The independent grade requires a changed file, unchanged evidence, four public examples and six reserved inputs.

The scoped arm produced 4 correct files and 4 verified launcher outcomes. Overall counts retain interruptions. Costs include all attempts and are unavailable with no successes or missing usage. For a timed-out client the zero step and token fields mean no complete usage record was returned. The native session that timed out completed in 36.28 seconds on [a separate retry](recheck.json) and left the original file unchanged. The table retains the original timeout. The p95 is the maximum of four observations. The pilot ran alongside release checks. It repeated the same tasks after server corrections and does not establish generalization to classes or to other models. Keep automatic routing opt-in.

## Release verification

- [Rust checks](rust.json) include 143 passing tests, formatting, strict Clippy and the production unwrap lint.
- [Client checks](client.json) include 87 Node tests and six Python suites. [Negotiation](automatic.json) covers 12 profiles and four three-call repairs.
- [Validation](validation.json) covers eight release stages including installation, cancellation, grading and the two strict workflows. [Behavior](behavior.json), [project](project.json), [automation](automation.json), [assistance](assistance.json) and [cost](cost.json) contain the other controls.
- [Independent acceptance](specialists.json) covers 62 Python and JavaScript cases. All [15 negative completion cases](completion.json) were refused and all four [invalid replay cases](replay.json) remained unverified. The RC2 suite also checks weak and strong TypeScript and Go test suites. [Additional checks](auxiliary.json) cover launcher selection, repair guidance and the paired evaluator.
- The verifier now generates valid SQLite conflict mutations. Nested Python import errors use the concrete exception in the retry counter. Caller analysis now distinguishes a local instance from an imported class hidden by a parameter. The CI fixtures track concurrent response IDs, actual resources and explicit cache-miss assertions.

To repeat the offline release checks from a matching checkout, use a fresh output directory.

~~~powershell
cargo build --release --locked --offline
python tests/rc2_checks.py --out target/rc2-repeat --extended
~~~

The optional local model pilot is separate. See `python tests/live/rc2_local.py --help` for the required local model, runtime and executable. No hosted model, deployment or client registration is required.
