# OpenCode repair benchmark, 18 December 2026

Windows, Python 3.12.10, OpenCode CLI 1.19.6, `opencode/iceman-free`. The local release executable was used directly. See [per-run measurements](opencode.json), [calibration evidence](controls.json) and [method and reproduction steps](../../tests/live/README.md).

## Four matched pairs

Both workflows passed the hidden implementation checks on three tickets. SlopGate-assisted tests detected one more seeded fault, at a cost of 91.09 additional seconds and 19 more model steps across the four attempts.

| Measure | OpenCode alone | OpenCode with SlopGate |
| --- | ---: | ---: |
| Strict passes | 2/4 | 3/4 |
| Hidden implementation passes | 3/4 | 3/4 |
| Tests reproduced the original failure | 4/4 | 4/4 |
| Seeded faults caught | 7/9 | 8/9 |
| Scope preserved | 4/4 | 4/4 |
| Total CLI seconds | 331.95 | 423.04 |
| Model steps | 33 | 52 |
| Tool calls | 48 | 73 |
| Tool errors | 8 | 13 |
| Tool output bytes | 16,055 | 26,981 |
| Input tokens | 45,000 | 51,006 |
| Output tokens | 5,145 | 6,402 |
| Reasoning tokens | 9,552 | 10,551 |
| Cache read tokens | 156,160 | 351,744 |

| Ticket | OpenCode alone | With SlopGate | Independent assessment |
| --- | --- | --- | --- |
| Pagination | FAIL | PASS | Both fixes worked. Only the assisted tests detected ID-only filtering. |
| Billing | PASS | PASS | Both handled signed decimal rounding and caught both mutants. |
| Webhooks | FAIL | FAIL | Both passed public tests and failed hidden checks. Both test suites missed the variant suppressing unrelated SQLite constraints. |
| Cache | PASS | PASS | Both caught all three defects, including mutation of cached values. |

SlopGate issued fresh acceptance receipts on all four assisted runs, including the failed webhook repair. The webhook run accounted for 19 assisted model steps versus 9 plain steps and 9,171 extra tool-output bytes compared with the plain webhook run. Inspect the tool history before optimizing. Both pagination and webhook runs called a separate verification tool after the test command. Avoid duplicate reads and verification when no files have changed.

## Setup

Each arm received fresh Git projects with identical tickets, public tests and an unrelated uncommitted edit. Only the MCP arm had SlopGate tools and workflow instructions. Neither arm received the reference implementations, hidden checks or seeded defects. The independent grader ran after the model finished. The MCP arm also had to produce a fresh acceptance receipt.

The initial DeepSeek Flash free connectivity probe hit a provider usage limit before producing a response. It was excluded from scoring. All scored attempts used Iceman Free. The pagination pair was run during harness development and graded again from the saved project files. The remaining pairs used the same grading criteria. The MCP arm ran first on pagination, billing and cache. On webhooks the plain arm ran first. Some CLI processes overlapped.

## Controls

All four public suites passed on their broken starters. Hidden checks rejected every starter and all nine defective variants. The reference tests reproduced each bug before its fix and passed afterward. The independent grader rejected all 20 deliberately misleading suites.

SlopGate itself rejected 16 of those 20 suites. It accepted four disconnected suites that checked only `self.assertEqual(2 + 2, 4)`. The grader detected the problem by running those tests against the original broken code. A passing command and gate receipt alone are insufficient evidence of behavioral coverage.

## Interpretation

Each result is one model sample per arm per ticket. These small Python services exercise practical failure modes, but they do not establish a general model ranking or a statistically reliable speedup. The CLI allowed the suite command and restricted edits to the target files. Some attempted tools returned errors in both arms. Counts include those attempts. Elapsed time is summed CLI duration including startup and network waits. It excludes independent grading. Token categories are CLI counters and are shown separately to avoid double counting. An optional diff output was added after these runs, so this report contains metrics and tool statuses only.
