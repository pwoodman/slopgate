# Repairing a single Python function

## What failed

The [previous experiment](TRANSFER.md) had six Python exercises. Two MCP submissions passed on the first try. Every remaining public failure triggered a whole-file rewrite. Those rewrites solved zero of four exercises. A 650-character log tail often omitted the failing caller or earlier assertions. One answer ran out of output tokens. The failure logs also showed incompatible representations, incorrect ordering and incorrect validation.

## Test design

This is a diagnostic replay of the four failed first MCP submissions. Each received one new Qwen4-35B-A3B reply with the previous specification, original submitted source and selected public caller evidence from SlopGate. The new request asked for one function, with the same 1,800 output-token cap. The recorded model and server hashes had to match. The replay driver called the MCP. The model did not decide whether to use it.

The harness ran submitted Python only in the existing offline WASI sandbox. It provided the MCP temporary directories with just implementation and public test files. It kept a candidate only if all public test identities matched, no previously passing case failed and at least one additional case passed. Otherwise it kept the initial submission. It recorded every selection before grading on the reserved tests and complete original suites. No hidden failure, reference solution, extra retry or task-specific answer was supplied to the model.

## Cost of just the four retries

| Measure | Previous full rewrites | Scoped replies |
|---|---:|---:|
| Input plus output tokens | 10,664 | 6,517 |
| Output tokens | 3,497 | 747 |
| Model processing seconds | 489.4 | 183.1 |
| Outputs stopped at length cap | 1 | 0 |
| Full passes in the live retry run | 0 | 0 |

Times sum the local server's prompt and generation timings, excluding startup, initial submissions and grading. Builds overlapped part of the new run. The context, output protocol and application guards changed together. Two rejected formats and one unchanged function also cut generation short. Treat the cost difference as an observation from this sample. This does not measure general speed or accuracy across Aider Polyglot.

## Failure analysis

* Simple Linked List needed compatible insertion, traversal and removal behavior. The reply duplicated the existing iterator. SlopGate rejected the unchanged definition.
* Tree Building returned a plausible definition with an extra word in the name label. The initial client rejected the label before checking the code.
* Zipper supplied an indented method with the same static decorator already present. The first client stripped only the first line's indentation and the original guard rejected the result.
* Bowling supplied a complete edit. Public passing cases dropped from 12 to 7. The selection rule kept the previous implementation.

## Rechecking the same four replies

The revised client accepts one optional word, function or method, before a valid symbol name and preserves indentation. It still rejects an unfinished generation or an ambiguous label. The MCP validates the original signature, accepts a matching decorator prefix, and checks the resulting definition and file before editing. No new model output was requested. This is a post hoc check on saved replies. It cannot estimate success on fresh tasks.

| Exercise | Original public passes | Candidate | Retained | Full suite |
|---|---:|---:|---:|---|
| Simple Linked List | 8/10 | Unchanged | 8/10 | Fail |
| Tree Building | 4/7 | 6/7 | 6/7 | Fail |
| Zipper | 1/7 | 0/7 | 1/7 | Fail |
| Bowling | 12/16 | 7/16 | 12/16 | Fail |

Retained public passes rose from 25 to 27 out of 40. Only Tree Building improved. Its remaining public failure involved a different exception message. Zipper tried to call a missing method on a local class. The final MCP surfaces such new calls as an advisory. It cannot rule out inheritance or dynamic binding. The linked-list reply left the original bug in place. Bowling used the wrong bounds and rejected legitimate later rolls.

All four still failed their reserved and full suites. Combined with the two unchanged first-try successes from the original six, this leaves 2/6 full passes. No new plain arm was run. A fresh comparison should give both arms equivalent public feedback and edit budgets. Include cases where a correct change needs multiple coordinated methods. Keep public regressions visible and grade every submission independently.

The regression comparison inside SlopGate is advisory and uses complete assertion-only runs. The isolated experiment has its own conservative selection rule for public WASI runs with complete test identities, including runtime errors. Discarding a candidate here does not imply automatic rollback in an editor.

## Reproduction

Use the original transfer study and its pinned WASI and model dependencies. Choose new output directories. The live command starts a local server. Replay checks the recorded submission digest and reuses all responses without inference.

```powershell
python tests/live/paired/targeted.py target/q4study/new-try --from-run target/q4study/transfer2 --live
python tests/live/paired/targeted.py target/q4study/new-replay --from-run target/q4study/transfer2 --replay target/q4study/new-try
```
