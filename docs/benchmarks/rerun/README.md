# SlopGate rerun on 18 December 2026

OpenCode CLI 1.19.6 ran the same four repair tickets with opencode/iceman-free in eight fresh Git workspaces. The prompts, starter files, hidden checks and grading criteria were unchanged. Only the assisted arm used SlopGate and its workflow instructions. The first pair in each batch started with MCP and the other started with plain OpenCode. Two batches ran concurrently. Times are summed CLI durations including provider latency and startup, excluding grading.

[CLI results and submitted diffs](opencode.json) | [Offline controls](controls.json) | [Earlier run](../RESULTS.md) | [Grading method](../../../tests/live/README.md)

## Findings

The updated MCP returned 51% fewer tool-output bytes, used 25% fewer model steps and finished 16% faster than the earlier MCP run. In this rerun, plain OpenCode and assisted OpenCode both solved all four hidden implementation checks. The assisted workflow used 23% fewer tool-output bytes than plain OpenCode, but required five more model steps and 6,606 more input tokens. The time difference between them was 8.61 seconds across four tickets.

Only two of the four assisted repairs met the stricter test-quality standard, compared with three plain repairs. All eight sets of submitted edits reproduced their original grades after being reapplied to fresh workspaces. No attempts were dropped.

## Measurements

| Measure | Earlier MCP | Plain rerun | MCP rerun |
| --- | ---: | ---: | ---: |
| Strict passes out of 4 | 3 | 3 | 2 |
| Hidden implementation passes out of 4 | 3 | 4 | 4 |
| Regressions reproduced out of 4 | 4 | 4 | 3 |
| Scope preserved out of 4 | 4 | 4 | 4 |
| Seeded faults detected out of 9 | 8 | 8 | 7 |
| CLI seconds | 423.04 | 365.13 | 356.52 |
| Model steps | 52 | 34 | 39 |
| Tool calls | 73 | 50 | 48 |
| Tool errors | 13 | 9 | 7 |
| Tool output bytes | 26,981 | 17,234 | 13,215 |
| Input tokens | 51,006 | 40,491 | 47,097 |
| Output tokens | 6,402 | 4,875 | 5,140 |
| Reasoning tokens | 10,551 | 11,762 | 8,612 |
| Cache read tokens | 351,744 | 168,960 | 213,504 |

## Independent grades

| Ticket | Arm | Hidden tests | Faults detected | Strict grade | Steps | Seconds |
| --- | --- | --- | ---: | --- | ---: | ---: |
| pagination | mcp | PASS | 1/2 | FAIL | 9 | 88.67 |
| pagination | plain | PASS | 2/2 | PASS | 8 | 68.11 |
| billing | plain | PASS | 2/2 | PASS | 8 | 100.69 |
| billing | mcp | PASS | 2/2 | PASS | 8 | 64.58 |
| webhooks | mcp | PASS | 1/2 | FAIL | 10 | 101.66 |
| webhooks | plain | PASS | 1/2 | FAIL | 10 | 110.69 |
| cache | plain | PASS | 3/3 | PASS | 8 | 85.64 |
| cache | mcp | PASS | 3/3 | PASS | 12 | 101.61 |

The pagination repair passed hidden checks. Its assisted regression tests let an ID-only filter pass because IDs increased with timestamps. The webhook repair now preserves unrelated SQLite constraint failures. Its assisted tests caught the broad suppression variant. Replaying the overwrite variant showed an assertion failure followed by a Windows file-lock error when cleanup attempted to delete an open database. The strict grader gives no detection credit when a test errors.

## Controls and limitations

The gate blocked 20 of 20 misleading suites, up from 16. All four valid controls still passed. A separate regression runs the same duplicate-only tests against two SQL implementations. Both commands succeed, but only the version targeting the intended unique key receives acceptance.

The gate uses source heuristics. It cannot guarantee a test exercises all relevant behavior. A fresh receipt can still accompany a failed independent grade. These small synthetic Python services and one trial per ticket provide a diagnostic comparison. Provider latency, cached context, model variation and parallel workloads affect the measurements. Token counters are reported separately to avoid assuming that the categories are additive.
