# Local Qwen 4 repair quality

**8/8 completed repairs, 8/8 independent strict passes with local acceptance and 19/19 seeded faults detected.** One complete run on the final build achieved these results with zero timeouts. The earlier attempts remain below.

## Results

| Eight attempts per build | First build | Second build | Final build |
| --- | ---: | ---: | ---: |
| Functional passes | 6 | 7 | 8 |
| Strict passes | 5 | 7 | 8 |
| Strict passes with local acceptance | 5 | 7 | 8 |
| Eligible fault detections out of 19 | 14 | 18 | 19 |
| Model steps | 91 | 85 | 67 |
| Tool output and error bytes | 44,149 | 38,820 | 30,501 |
| Client seconds | 519.44 | 509.29 | 405.55 |
| Wall seconds including setup and grading | 537.67 | 530.09 | 422.94 |
| Timeouts | 1 | 1 | 0 |
| Input tokens | 63,846 | 60,963 | 59,140 |
| Output tokens | 17,754 | 17,169 | 15,552 |
| Cache reads | 811,640 | 733,233 | 457,761 |

| Ticket | First build | Second build | Final build | Final detections | Steps | Client seconds |
| --- | --- | --- | --- | ---: | ---: | ---: |
| inventory | Pass | Pass | Pass | 3/3 | 7 | 42.06 |
| webhooks | Missed fault | Pass | Pass | 2/2 | 14 | 96.12 |
| retry_after | Failed hidden checks | Pass | Pass | 2/2 | 7 | 47.06 |
| intervals | Pass | Pass | Pass | 3/3 | 10 | 52.08 |
| signed_query | timeout | timeout | Pass | 2/2 | 8 | 41.56 |
| pagination | Pass | Pass | Pass | 2/2 | 8 | 46.06 |
| billing | Pass | Pass | Pass | 2/2 | 5 | 37.05 |
| cache | Pass | Pass | Pass | 3/3 | 8 | 43.56 |

Saved code and tests are included for the [first run](first.json), [second run](second.json) and [final run](quality.json). The fault column shows how many seeded variants caused assertion failures on the final build. Only suites passing candidate and reference and failing by assertion on the original contribute to eligible detections.

## What changed

* Inventory fixtures used lowercase keys even though the imported helper uppercased lookups. The server now identifies simple direct casing helpers and reports the stored format at task start and on failures.
* The first webhook tests called SQLite directly for a constraint failure. The revised guidance identifies the production write function and recommends exercising that function inside an exception assertion, with cleanup registered before assertions.
* The first retry code treated a long digit string as malformed. Guidance now distinguishes valid input above the cap from the invalid-input fallback and calls out zero and long zero padding.
* The first signed-query attempt timed out after expecting an escaped tilde. Guidance now distinguishes unreserved characters from percent-encoded values. The second attempt chose two values that sorted the same way before and after encoding. The final version computes a counterexample from a few sample characters using RFC 3986 encoding. An unchanged repair patch is rejected without a write or command.

The server sees the worktree and the user task. It receives no hidden test, reference implementation, seeded mutation or prior answer from the benchmark. These are familiar tickets whose failures informed the guidance. This trial measures progress on those repairs. It cannot establish general accuracy on unseen repositories, other languages or other models.

## Method

[The trial](../../../tests/live/quality_trial.py) used the automatic launcher registration and the same local qwen4-35b-a3b model through OpenCode 1.19.6 on Windows x64. Three complete assisted runs used the same fixed order and original prompts. Both retained native tools and the same restricted unittest command. Each ticket got one client attempt per build in a new temporary Git project with an unrelated edit and a 150-second limit. The [prior comparison](../routing/README.md) used a different order and included a plain arm. This study has no fresh plain arm. Local compilation and validation overlapped some attempts. Times and client token counters are descriptive. A timed-out step can have missing counters.

Functional success requires normal client completion, exactly the two authorized changed files, and passing public and hidden checks. Strict success also requires the generated suite to pass on both the submission and the independent reference, fail on the original through an assertion, and detect every seeded fault through assertions. Empty, skipped and crashing suites do not count. The last quality measure also requires an observed local acceptance file. That receipt alone does not prove correctness. All grades were reproduced by running the saved code and tests again. The independent replay checks candidate behavior and cannot establish the order in which the model edited files.

Ten supplemental production checks covered seven retry boundaries, a second SQLite unique index, an isolated empty range and inventory rollback. The [first build](first-extra.json) failed the long digit string. Both the [second build](second-extra.json) and [final build](extra.json) passed all ten. These additional checks are reported separately. Nine tool errors occurred during the final run. The client recovered before completion in every case.

## Evidence

[Release validation](validation.json), [Rust tests](rust.json), [negative controls and their corrected counterparts](controls.json), [automatic client checks](automatic.json), [artifact hashes](ledger.json) and [reproduction instructions](../../../tests/live/README.md). Each build has a separate executable hash. Only replay trusted code in a disposable environment.
