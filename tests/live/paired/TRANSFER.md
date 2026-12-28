# What SlopGate can help an agent repair

## Findings from the earlier 145 pairs

The earlier Qwen4 routed trials produced identical final code in both arms on all ten Python editing exercises. Eight submissions passed the small public check and none passed the full suite. The sampled assertion tails identify examples of failure, not exhaustive diagnoses.

| Observed failure | Useful assistance | Limit |
|---|---|---|
| Byte groups emitted in the wrong order, reversed folds, and duplicate students appearing in a roster | Show caller argument order, expected sequence type and the first difference. Try a noncommutative operation, repeated input and a changed order. | A tool cannot infer the intended algorithm from one output. |
| Transposed lines lost spaces, exception messages differed by punctuation, and validation selected the wrong exception | Identify exact text and validation branches from a public failure. | An undocumented message in a hidden grader cannot be guessed reliably. |
| A single closed domino was rejected and an initial letter was classified incorrectly | Exercise the boundary separately and rerun the full suite. | A minimized case passing cannot establish correctness. |
| Explanatory prose appeared in Python output | Check syntax and completion status before applying a generated file. | A clipped file needs a complete replacement. |
| RepoBench predictions used the wrong module receiver, keyword arguments or variable name | Link a call that actually appears in the requested pages to its definition. | Exact next-line grading can reject other valid implementations. The earlier pilot supplied concatenated snippets. There is no measured gain on the original RepoBench tasks from these changes yet. |
| Tool facts contradicted in the final answer | Expose directly measured fields separately from model statements. | A client must decide how to present the result. The server cannot control a model's answer. |

Pure calculation errors, unspecified formatting and alternative API argument spellings also appear in the logs. There is no general justification to expose project tools for unrelated arithmetic or retail tasks.

## Fresh editing experiment

Six previously unused Python exercises came from the same pinned Aider repository revision. This is a local diagnostic subset. Both arms received the same specification, starter and initial excerpt of public tests. Alternate test methods in source order were reserved for independent grading. The public subset was run in an isolated WASI Python environment. Failure allowed one retry in either arm with the same feedback budget. The MCP arm additionally received static call links from ordinary inspect requests, when available, and a diagnosis for reported public test output. The deadline and token caps were equal.

Reference implementations passed both partitions and the full unmodified suites. All 12 submissions were recorded before a held-out test was run on any submission. The grading writer initially attempted to save two timestamps under the same field. The corrected writer preserved the original submission time and used a separate grade time. Grading resumed from the unchanged submissions, without resampling. No solution, held-out file, reference output or hidden failure was supplied to the agent or MCP workspace. Qwen4 ran locally with temperature zero and seed 43.

| Exercise | Full suite size | Plain | With MCP | Evidence |
|---|---:|---|---|---|
| Robot Name | 4 | Fail | Pass | Plain released an old name on reset, allowing reuse. The other implementation kept reserved names. |
| Simple Linked List | 20 | Fail | Fail | Both produced the reverse of an expected sequence. |
| Tree Building | 13 | Fail | Fail | Both returned an unexpected child ID. |
| Poker | 37 | Fail | Pass | Plain ranked four of a kind above an ace-low straight flush. |
| Zipper | 14 | Fail | Fail | The MCP submission accessed a dictionary as an object. |
| Bowling | 31 | Fail | Fail | The plain version accepted illegal play. The MCP retry ended at the output cap with incomplete fenced source and failed to import. |

Both arms passed two public subsets. Only the MCP arm passed two held-out subsets and two full suites. Both wins came on the first attempt. Each arm retried four exercises and converted none into a full pass. The outcomes matched across two additional executions per submission, including failures. These are repeated grading runs, not independent model trials.

The MCP arm used 19,618 tokens and 996.5 seconds against 17,481 tokens and 764.1 seconds for plain Qwen. Five of six cases received caller links. A small sample and differences in generated code length limit attribution. Some system testing overlapped initial model setup. These measurements exclude final grading time. Keep the additional context bounded and do not add a second retry solely because a previous attempt failed.

## Evidence interpretation

On eight balanced public knockouts, the model answered NO to every question both with a short status and with a plain-language explanation. Both scored 4/8. The checks executed three stable controls and repeated each change twice. The model's incorrect answers stayed incorrect in the evaluation. A presentation improvement alone did not resolve the issue.

## Reproduction

Use the [pilot setup](README.md) for the model fingerprint, dependencies, WASI interpreter and release binary. Run these commands from the project root with fresh output directories.

~~~powershell
python tests/live/paired/transfer.py target/q4study/transfer-new --live
python tests/live/paired/transfer_results.py target/q4study/transfer-new
python tests/live/paired/grounding.py target/q4study/transfer-new target/q4study/ground-new
~~~

The first command runs local inference. Omit --live for reference checks only. Use --grade-only with an unfinished study only when every submission is present. Keep the raw evaluation files private. The ordinary MCP server contains no exercise names, expected answers or benchmark routing rules.

## Follow-up on interpretation

We reused the eight knockout fixtures above, asked each question in both directions and placed the question after the same full structured tool result in both arms. This exploratory comparison addresses interpretation of evidence and is separate from the initial eight-question test. It does not add new independent cases.

| Response protocol | Correct final decisions | Tokens |
|---|---:|---:|
| Answer the question directly | 12/16 | 2,978 |
| State what happened before answering | 14/16 | 3,770 |

Scoring checks the final decision. It does not certify the preceding explanation. In the two remaining errors the model described passing tests but then denied they passed. One correct answer repeated the question instead of giving the requested observation. The second protocol used 26.6% more tokens. Keep an observed result visible in the UI even if an agent disagrees. A client can read the boolean observed.tests_failed_with_knockout for a public trial, display the supplied conclusion and label conflicting agent interpretations separately. Missing or inconclusive reports should remain unknown. A trial does not waive final verification.

See the [scoped repair follow-up](TARGETED.md) for measured retry costs and failure analysis.

## Priorities

1. **Critical** Preserve independent checks and surface failed imports, truncation and test results directly. Never convert an agent statement into execution evidence.
2. **High** Prefer a failing call and its implementation over several unrelated excerpts. The current links cover common Python imports and same-block instances, plus relative JavaScript and TypeScript function imports. They are bounded static matches from the requested pages. They cannot resolve arbitrary reassignment, reflection or dynamic dispatch.
3. **High** Measure whether narrower change requests can correct a failed boundary without rewriting the whole file. The current feedback did not convert a retry into a full pass. One rewrite was clipped.
4. **Medium** Repeat with more independent projects before enabling any additional always-on prompting. The two successes here cannot establish a general benefit.
