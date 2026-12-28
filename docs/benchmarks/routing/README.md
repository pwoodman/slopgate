# Automatic launcher comparison

## What changed

The OpenCode launchers inspect the project and its existing policy before registering tools. They leave single-file work outside Git with native tools, offer six repair tools for small Python projects with an approved test suite, and keep general MCP discovery for mixed projects. [Selection rules and overrides](../../AUTOMATION.md) explain the limits. Existing manual server registrations keep their behavior.

## Main repair trial

The [16 saved submissions](paired.json) were independently executed again with identical grades. The assisted arm used SlopGate in every ticket. The plain arm had two strict passes and the automatic arm had four. The exact two-sided paired sign test gives p = 0.625 with three launcher wins, one plain win and four ties. The two arms shared only one strict success. These results are exploratory.

| Eight tickets per arm | Plain OpenCode | Automatic launcher |
| --- | ---: | ---: |
| Functional passes | 5 | 6 |
| Strict passes | 2 | 4 |
| Client timeouts | 2 | 1 |
| Model steps | 157 | 121 |
| Tool calls | 166 | 118 |
| Tool errors | 50 | 9 |
| Tool output and error bytes | 131,441 | 82,642 |
| Client seconds | 539.92 | 583.83 |
| Wall seconds including setup and grading | 559.92 | 602.52 |
| Median wall seconds | 43.85 | 57.84 |
| Maximum wall seconds | 153.156 | 152.484 |
| Input tokens | 69,093 | 72,517 |
| Output tokens | 19,217 | 22,144 |
| Cache read tokens | 1,663,382 | 1,235,587 |
| Functional saved artifacts | 6 | 7 |
| Eligible fault detections out of 19 | 10 | 11 |
| Strict passes without billing | 2 | 3 |

| Ticket | Plain | Automatic | Steps plain / automatic | Local acceptance |
| --- | --- | --- | ---: | --- |
| cache | Strict pass | Strict pass | 12 / 6 | Yes |
| billing | Reference error | Strict pass | 8 / 6 | Yes |
| inventory | timeout | timeout | 49 / 51 | No |
| intervals | Strict pass | Missed fault | 8 / 6 | Yes |
| webhooks | timeout | Original error | 56 / 26 | No |
| pagination | Missed fault | Strict pass | 8 / 4 | Yes |
| signed_query | Missed fault | Strict pass | 8 / 11 | Yes |
| retry_after | Functional failure | Functional failure | 8 / 11 | Yes |

The automatic arm used 22.9% fewer model steps and 37.1% fewer tool output bytes. Its reported input rose 5.0%, output rose 15.2% and wall time rose 7.6%. Input plus output across all attempts per strict pass was 23,665 assisted and 44,155 plain. This ratio depends strongly on the small number of successes. Cache reads are separate. Missing work after a timeout may be absent from step counters. Client tool bytes precede plugin transformations. No monetary cost is inferred.

### Method and caveats

OpenCode 1.19.6 ran local qwen4-35b-a3b at the loopback endpoint. The [runner](../../../tests/live/route_trial.py) used the same prompts, service tickets, fixed order and 150-second client limit as the [dedicated trial](../repairs/README.md). Both arms could read files, edit the two target files and run the same approved unittest discovery command. The launcher arm used the actual selection and registration functions and a protected policy allowing only that suite. It retained native tools. These tickets were previously studied and informed the changes. One run per arm on Windows, concurrent local builds and shared model caches limit generalization.

Each functional pass required completion, correct edit scope and green public and hidden checks. A strict pass also required meaningful failures on the original and every seeded fault, plus passing model and reference implementations. Errors and skips earned no credit. The [sensitivity report](sensitivity.json) excludes fault detections from suites failing on candidate or reference. It includes leave-one-out costs. Raw failures alone can inflate apparent fault detection.

* Billing includes a plain test for None outside the stated string domain. Dropping billing leaves three strict launcher successes and two plain across seven tickets.
* Both inventory runs timed out. Both saved production fixes passed hidden checks, while their fixtures failed on correct code. The assisted run cycled through inspections, tests and logs.
* The assisted webhook code used the specific SQLite conflict target. It passed the [additional unique-index check](webhook-extension.json) that the plain fix failed. Its regression suite still errored on the original database code. No strict credit.
* The assisted signed-query tests caught both ordering faults, including the one missed by both prior submissions. The retry submission capped the fallback but explicitly expected a valid zero to choose the default. The [independent boundary checks](boundaries.json) separate these cases.
* Six local acceptance files were observed. Independent grading exposed a masked interval test and a wrong zero expectation. A receipt only covers the checks actually run.

An initial [interrupted run](interrupted.json) stopped after one assisted cache attempt when the runner changed during a correction to the sort-key probe. The full trial restarted with frozen inputs. The interrupted attempt is excluded from the totals.

## Standalone files

The [24 completed HumanEval attempts](standalone.json) used the follow-up binary. Each arm passed 12/12 with 37 model steps. Automatic selection took 0.14 seconds across the sample. Both arms had the same client settings hash, and no MCP tools were offered or called. Automatic input was 42,569 tokens against 42,581 plain. Output was 3,493 against 3,178 and client time was 141.80 against 137.75 seconds. These are two native runs with ordinary variation. The earlier optional-tools sample used 21.9% more input.

The first standalone collection stopped after one client call because the report lacked the model field. No answer was archived in that attempt. The corrected harness saved the model, restarted from the first task and independently regraded all 24 answers in WASI.

## Follow-up build

The main trial measured binary `a10836ff7fe1` and the [base repair plugin](../../../install/repair-base.mjs). The release binary `69958b6a4d3d` adds an equality-filter probe for simple Python for loops. The [replay controls](final-checks.json) rejected the three problematic submissions from the earlier study and accepted their references. On the interval miss, a duplicated endpoint inside a larger interval concealed the missing filter. The follow-up rejected that suite and accepted the isolated zero-width example, which caught all three seeded faults.

The launcher also warns when the same failed suite recurs three times without an intervening edit or command change. It preserves the diagnostic. The warning is advisory. It cannot compel an agent to stop. The follow-up asks the model to derive boundary expectations independently from the request.

Three exploratory single-arm repeats used the release executable. None changes the eight-ticket scores.

* The [retry repeat](retry.json) passed in five steps and 40.56 client seconds. It passed all seven [independent boundary checks](boundaries.json). This demonstrates one successful repair. It does not prove the model will always choose the correct expectation.
* The [inventory repeat](followup.json) timed out at 150 seconds after 37 steps. The [additional fixture guidance](fixture.json) also timed out after 38 steps. Both saved production fixes passed hidden tests, but the suites failed on the reference. The gate withheld acceptance. The logs establish repeated tool usage. They cannot establish whether the model read the warning.
* The [manual diagnostic](fixture-diagnostic.json) changed only the stored dictionary keys in the first repeat from lowercase to their established uppercase form. It retained raw order inputs. This isolated change passed both implementations, failed the original and caught every seeded inventory fault. This correction was made outside the model trial.

The release includes [fixture guidance](../../../install/repair.mjs) above the [recovery prompts](../../../install/repair-recovery.mjs). The first two repeats used the recovery prompts. The final inventory attempt also used the fixture guidance.

The [ledger](ledger.json) separates trial and release digests. The [release validation](final-validation.json), [Rust tests](final-rust.json), [native checks](final-native.json) and [negative replay results](final-negatives.json) cover the follow-up binary. [Reproduction instructions](../../../tests/live/README.md) include commands that execute native generated Python. Use a disposable environment and trusted inputs. Timing and accuracy results do not cover other platforms or languages.
