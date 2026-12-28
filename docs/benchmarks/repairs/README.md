# SlopGate paired repair study

**Six strict repairs with SlopGate and three with plain OpenCode across eight custom Python tickets.** SlopGate reduced model steps by 37.8%, input tokens by 43.3% and tool output by 70.3%. It generated 12.6% more output tokens. The overall time saving depends on a single timeout. This sample is too small to establish an accuracy advantage across repositories or languages.

[All attempts with source and tests](paired.json) | [Sensitivity analysis](sensitivity.json) | [Study runner](../../../tests/live/repair_benchmark.py) | [Reproduction instructions](../../../tests/live/README.md)

## Results

| All eight attempts per arm | Plain OpenCode | SlopGate repair profile |
| --- | ---: | ---: |
| Completed within the client limit | 7 | 8 |
| In-scope saved code passing public and hidden checks | 6 | 7 |
| Functional passes including completion requirement | 5 | 7 |
| Strict passes including completion and test requirements | 3 | 6 |
| Faults detected by eligible tests | 11/19 | 18/19 |
| Steps reported by the client | 119 | 74 |
| Tool calls including errors | 129 | 76 |
| Tool errors | 14 | 4 |
| Tool result and error bytes | 119,947 | 35,656 |
| Input tokens | 66,740 | 37,824 |
| Output tokens | 12,356 | 13,909 |
| Cache reads | 1,088,549 | 344,433 |
| Input plus output per strict pass | 26,365 | 8,622 |
| Client seconds | 435.24 | 384.08 |
| Setup seconds | 1.97 | 2.16 |
| Grading seconds | 6.72 | 7.05 |
| Total wall seconds including overhead and cleanup | 450.39 | 400.37 |
| Median wall seconds | 44.40 | 44.13 |
| Nearest-rank p95 wall seconds | 152.41 | 80.36 |

The p95 is the slowest attempt in a sample of eight. Token counts sum reported steps, including available counters on timeout. Unreported work on an interrupted step is unknown. Cache reads are separate. Bytes measure client tool events before any prompt transformation. These measurements do not establish billing or the length of the model's final context.

| Ticket | Plain result | SlopGate result | Steps plain / assisted |
| --- | --- | --- | ---: |
| Cache | Strict pass | Strict pass | 10 / 5 |
| Billing | Reference error | Strict pass | 9 / 7 |
| Inventory | Timeout and failing regression | Strict pass | 49 / 20 |
| Intervals | Strict pass | Strict pass | 10 / 9 |
| Webhooks | Hidden failure | Strict pass | 15 / 15 |
| Pagination | Strict pass | Strict pass | 8 / 7 |
| Signed query | Missed one fault | Missed one fault | 9 / 6 |
| Retry delay | Hidden failure | Hidden failure | 9 / 5 |

## How sensitive is the result?

* Strict outcomes had three SlopGate-only wins and five ties (two-sided exact sign p = 0.25). Functional outcomes had two SlopGate-only wins and six ties (p = 0.50). Ties include shared failures.
* The billing test from plain OpenCode supplied None outside the requested decimal-string domain. It raised an error on the reference. Both implementations passed hidden checks. Removing that ticket leaves **5/7 against 3/7** strict passes.
* Plain inventory code passed the hidden tests, but its regression suite failed on its own fix and the reference. The client timed out. Removing inventory leaves **336.31 seconds assisted against 297.98 plain**. Input still falls from 43,370 to 31,694.
* On the three tickets both completed strictly, SlopGate used 21 steps and 14,048 input tokens against 28 and 19,121. It took 143.61 seconds against 135.59. This is a descriptive subset selected after scoring.
* Native shell permission errors and tool selection are part of these workflows. The comparison cannot isolate the effect of any single rule or plugin. Other local tests overlapped part of collection, so timings are approximate.

## What slipped through

SlopGate produced acceptance files for all eight attempts. These record local verification at the time of the run. Independent grading found two gaps.

1. Both signed-query suites tested encoding and sorting separately. They missed an implementation that sorts before percent encoding. Include a pair whose relative order reverses after encoding.
2. Both retry fixes left the fallback uncapped. The hidden suite includes a limit below the default, huge numeric strings and thousands of leading zeros. Both suites caught the two seeded faults, demonstrating why fault counts alone are insufficient.

On SQLite webhooks, plain OpenCode caught every integrity error and returned False. The assisted implementation re-raised the missing-payload error. It still matched the text of a uniqueness error. In an [additional exploratory test](webhook-extension.json), a new unique index on payload triggered the same behavior in both submissions. Both failed. The reference targets only the tenant and event conflict and passed. This [schema extension](../../../tests/live/webhook_extension.py) was designed after reading the results and is excluded from the score.

## Method

OpenCode 1.19.6 ran local qwen4-35b-a3b on Windows x64 with identical ticket prompts, fresh temporary Git projects and a 150-second client limit. Seed 20261219 fixed ticket order. The starting arm alternated. Plain OpenCode used native reads, edits and one permitted test command. The assisted arm used six SlopGate repair tools and the same approved command. Both were asked to write a regression, run it on the original, repair production code and rerun tests. Independent grading checks final artifacts and cannot prove the agent followed the requested order.

The benchmark uses six prior tickets and two new ones. Calibration checked starter and reference behavior, hidden checks against each fault, and rejection of a tautological suite. Each ticket required changing only the production module and the regression file. Functional success requires a completed client, correct scope and passing public and hidden checks. Strict success adds tests that pass on the candidate and reference, fail by assertion on the original and detect every seeded fault by assertion. Errors, skips and empty suites earn no detection credit. The raw runner counts all fault failures. The table excludes three inventory failures from an invalid suite using the [derived analysis](../../../tests/live/repair_results.py). A fresh replay reproduced all 16 grades. Native Python runs in temporary directories with local account privileges. Regrade trusted inputs only.

## Optional tools on HumanEval

On the [original 12-task sample](qwen-optional.json) both arms passed 12/12 in 37 steps each. The optional arm used 51,866 input tokens compared with 42,555 plain (+21.9%), 2,590 output compared with 3,183 and 115.19 client seconds compared with 131.77. Qwen used native tools exclusively. All 12 assisted sessions recorded plugin activity, but zero duplicate bodies were compacted. This comparison demonstrates no live savings attributable to read compaction. The three offline plugin tests cover matching reads in either order, changed content and incomplete output.

The [calibration plan](control.json) used the same runner and executable. The auditor reconstructed all 24 answers and reran the HumanEval tests under WASI. The first audit used an incomplete fingerprint for the two-file runner. Recomputing it over both files matched the original recorded digest. Both the local and published answer audits then passed. These tasks are separate from the repair study.

## Verification

[117 Rust tests](rust.json), [release validation](validation.json), [client negotiation](automatic.json), [process cleanup](tree.json), [native checks](recheck-native.json), [negative replay controls](recheck-negatives.json), [repair workflow](recheck-workflow.json) and [artifact hashes](ledger.json). The release remains a private Windows candidate. See [implemented scope](../../PRIORITIES.md) for language and runner limits.
