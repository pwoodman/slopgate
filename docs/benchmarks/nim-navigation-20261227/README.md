# SlopGate on NVIDIA NIM and OpenCode

**Keep automatic navigation optional for small repairs with known file paths.** On 12 paired repairs, providing symbol and caller hints produced seven correct repairs versus nine with native tools alone. The new hints also produced the same seven passes as the earlier outline workflow with 20.2% fewer input tokens. The model never selected the optional SlopGate edit or inspection tools in either direct run. The harness supplied the hints automatically.

## Matched repair results

The four workflows cover 35 pairs on 12 recurring synthetic Python cases. The two sides started with matching files and prompts. Every scored submission was replayed under WASI against public and reserved tests. A pass also required a saved change within scope. Each row links to its audited metrics.

| Workflow | Pairs | Native passes | MCP passes | Native only | MCP only | Both passed | Both failed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [Outline](outline.json) | 12 | 8 | 7 | 2 | 1 | 6 | 3 |
| [Navigation](navigation.json) | 12 | 9 | 7 | 2 | 0 | 7 | 3 |
| [OpenCode stateful](interactions.json) | 5 | 4 | 2 | 2 | 0 | 2 | 1 |
| [OpenCode coordinated](scoped.json) | 6 | 3 | 6 | 0 | 3 | 3 | 0 |

## Time and context

Median seconds per attempt include hosted inference. OpenCode measures client time. Direct API timing also includes grading. Input and output counts are totals across completed attempts in the row, with input including cache reads. See the [method and retry accounting](METHOD.md) for interrupted requests and limitations.

| Workflow | Native median | MCP median | Native input | MCP input | Native output | MCP output |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Outline | 11.375 s | 10.945 s | 97,344 | 164,408 | 7,105 | 6,851 |
| Navigation | 11.172 s | 10.594 s | 93,609 | 131,217 | 6,778 | 6,516 |
| OpenCode stateful | 11.7 s | 24.94 s | 121,994 | 133,654 | 3,349 | 3,902 |
| OpenCode coordinated | 10.23 s | 23.86 s | 94,222 | 154,003 | 2,617 | 3,760 |

The harness made 35 repository searches and 20 symbol probes in the navigation arm. It supplied 9,204 bytes of context, down from 27,691 bytes for outlines. The model still made 52 native reads in that arm versus 47 in its control. Total input rose 40.2% over that control. The earlier 60-file [lookup comparison](../../SYMBOL_NAVIGATION.md) measured one search with an unknown file. Here, prompts already named the implementation and public test files.

## Which repairs changed outcome

Each cell shows the two outcomes in **native / MCP** order. A dash means the workflow did not include this case.

| Case | Outline | Navigation | OpenCode stateful | OpenCode coordinated |
| --- | --- | --- | --- | --- |
| `tile_wire` | Pass / Pass | Pass / Pass | — | — |
| `ribbon_sink` | Pass / Pass | Pass / Pass | Pass / Fail | — |
| `claim_desk` | Fail / Fail | Fail / Fail | Pass / Fail | — |
| `dispatch_lane` | Pass / Pass | Pass / Pass | Pass / Pass | — |
| `pair_meter` | Pass / Fail | Fail / Fail | Fail / Fail | — |
| `roster` | Pass / Fail | Pass / Fail | Pass / Pass | — |
| `parcel_board` | Fail / Fail | Fail / Fail | — | Fail / Pass |
| `sample_window` | Pass / Pass | Pass / Pass | — | Pass / Pass |
| `table_bookings` | Pass / Pass | Pass / Pass | — | Pass / Pass |
| `stock_transfer` | Fail / Fail | Pass / Fail | — | Pass / Pass |
| `job_queue` | Fail / Pass | Pass / Pass | — | Fail / Pass |
| `frame_reader` | Pass / Pass | Pass / Pass | — | Fail / Pass |

- On `roster`, the navigation-assisted repair passed every public check but broke insertion order for tied scores. On `stock_transfer`, the same arm failed quantity validation. Both native controls in that run passed. The navigation workflow had no exclusive wins.
- In the stateful OpenCode suite, three assisted attempts left the original source unchanged. Staging rejected proposals on `claim_desk` and `pair_meter`. On `ribbon_sink`, the client also submitted an invalid edit range. These rejections protected the files, but they did not resolve the tasks.
- On `parcel_board`, the scoped workflow reported a failed spelling check for missing IDs. A later proposal passed the staged checks and both independent suites. The native submission failed. This is an example of useful feedback on a particular case.
- On `job_queue`, native OpenCode passed the public and reserved checks but removed the `choose` function, violating the body-only restriction. On `frame_reader` it consumed the length byte of an incomplete frame. The scoped workflow passed both tasks.
- The coordinated MCP score was 6/6 after retrying an empty response on `table_bookings`. Counting that first attempt as a failure gives 5/6. No completed quality failure was replaced.

## Run completeness

All 70 scored submissions matched the independent replay. Across the four workflows, native passed 24/35 and assisted passed 22/35. The raw tally counts the same tasks under different conditions. It does not represent 35 distinct issues. Charging all three interrupted attempts as failures gives 20/35 assisted passes. The interruptions affected only assisted attempts. The counts exclude provider calibration and test harness controls.

## Interpretation

Use the search and caller tools when the relevant files or call sites are unknown. For these small, named-file repairs, automatic context did not eliminate redundant reads. The strongest reason to keep the independent grader is that public checks alone missed two of the five navigation-assisted failures. The control itself changed from eight to nine passes between the two direct runs. One run per workflow cannot establish a general improvement or regression.

The requested model was `nvidia/nemotron-3.5-super-vl-120b-a12b`. Calibration reported `private/nvidia/nemotron-3.5-super-120b-a12b`. The OpenCode client was version 2.6.6. The [method](METHOD.md) identifies the exact build, scoring rules, fixture preparation, reruns and reproduction commands.
