# NVIDIA NIM repair-quality follow-up

The 30% improvement target was **not established**. The changes below fix
reproduced integration and feedback problems, but the live comparisons are too
small and variable to establish a general quality improvement.

## Changes and controls

The OpenCode scoped-repair plugin now:

- Conservatively normalizes a pasted standalone call when the model trims only
  its first line and leaves later lines at the original indentation. Complex
  literals, strings and continuations are not rewritten.
- Allows a retained unsaved draft to be revised, and labels an observed state
  writer as a lead only when the failing caller references an existing drafted
  method. The assertion target remains primary.
- Recovers a replacement body explicitly embedded after `body>` or `<body>` in
  an exact method name. Ambiguous or malformed inputs are still rejected. A
  deterministic local model stub verified this path through real OpenCode,
  the actual MCP server and staged public tests.
- Shows an in-scope direct local helper from the current source call graph as
  an advisory lead when a focused caller has one. It cannot widen edit scope.
- Resets the three-attempt stall count only for reproduced, non-regressing draft
  progress with a newly fixed case or lower failure count. The absolute limit of
  six edit requests remains. Unmeasured improvements do not reset the count.

All 103 OpenCode tests passed ([log](node-tests.log)); 18 paired-harness tests
passed, including the real-client local-stub control. The Rust executable was
unchanged from the 147-test workspace run documented in the
[earlier comparison](../nim-exploration-20261224/README.md).

## Five-case development runs

| Run | Native | MCP | Notes |
| --- | --- | --- | --- |
| [Original](original-opencode.json) | 4/5 | 3/5 | Two MCP attempts safely rejected failing or invalid proposals and left the source unchanged. |
| [Indentation change](indent-only.json) | 3/5 | 2/5 | No observed improvement on this repeat. |
| [Draft feedback](draft-feedback-incomplete.json) | 2/4 | 3/4 | Four matched pairs completed. An empty provider response made the fifth MCP attempt incomplete; its native counterpart was not run. |

Do not extrapolate the incomplete four-pair result to five pairs. The model
produced different proposals across repeats; these results do not isolate the
effect of each code change.

## Six-case scoped comparisons

All three runs used identical initial files and task prompts within each pair.
Native used bounded OpenCode file tools. MCP additionally used scoped edits and
a trusted public-test bridge; model-generated code ran only in the WASI guest.
Both final candidates were independently graded against the full public suite
and reserved tests. The bridge staged only the `Public` class, not the separate
`Contracts` or reserved checks. Each run preflighted the reference solution and
the broken starter. The model had no general shell.

| Run | Native | MCP | Native median | MCP median |
| --- | --- | --- | --- | --- |
| [Before helper hint](six-case-before-helper.json) | 5/6 | 4/6 | 18.41 s | 38.56 s |
| [After helper hint](six-case-after-helper.json) | 4/6 | 5/6 | 15.00 s | 40.47 s |
| [After progress-budget fix](six-case-after-progress.json) | 5/6 | 5/6 | 9.69 s | 31.93 s |

The final run was a tie, not a 30% gain. Both arms failed `parcel_board` in the
middle run; in the final run native failed it while MCP passed, and MCP failed
`table_bookings` while native passed. The latter's staged attempts retained an
incomplete draft but did not fix an overlap boundary. The helper hint appeared
in `job_queue` feedback, but the model had already selected that helper; its pass
cannot be attributed to the hint. Median times include model, client and staged
verification overhead and are not population estimates.

The same six synthetic cases were used in the earlier outline experiment, and
`job_queue` and `parcel_board` informed this follow-up. These are development
retests, not an untouched holdout. One attempt per arm per run cannot establish
variance or causation; do not use the best row as a representative result. The
two arms also had different capabilities: only MCP received staged test feedback.
The local test client had an eight-context-turn limit, while scoped MCP retained
its own maximum of six edit requests.

The requested model was `nvidia/nemotron-3.5-super-vl-120b-a12b`; the server
reported `private/nvidia/nemotron-3.5-super-120b-a12b`. The executable and plugin
hashes are in each JSON result and current source hashes are in
[source-sha256.json](source-sha256.json). Per-attempt synthetic traces remain in
the matching `target/nim-scoped-*` and `target/repair-20261223-2344/nvidia-nim-*`
directories. Reproduce the six-case experiment with
`python tests/live/paired/nvidia_scoped_holdout.py --out NEW_DIRECTORY`; it
requires the prepared OpenCode and WASI fixtures, an NVIDIA credential, and
hosted model calls. Despite the filename, the six cases are **not** a fresh
holdout for this development cycle.
