# NVIDIA NIM exploration and repair trials

The [12-pair exploration report](REPORT.md) records the per-case outcomes,
provider-reported token usage and tool-selection counts. [results.json](results.json)
contains the complete grades and fixture preflight; each `CASE-ARM.json` file
contains the synthetic tool trace for one attempt. The fixture source and reserved
tests are defined in `tests/live/paired`, and no private project code was sent.

The requested endpoint model was `nvidia/nemotron-3.5-super-vl-120b-a12b`;
NVIDIA reported `private/nvidia/nemotron-3.5-super-120b-a12b`. Both arms used
temperature 0, thinking disabled, a maximum of eight model requests and up to
1,600 output tokens per request. They received the same contract, test file,
source file and bounded native tools. The MCP treatment also supplied an
automatic multi-file outline and exposed `inspect` and `patch_exact`; the native
arm did not receive that additional evidence. Both were prevented from running
tests during repair. The public and reserved tests were run independently inside
the existing WASI grader afterwards. All 12 reference solutions passed and each
starter failed at least one assertion with the expected test counts.

The model selected native tools in all 24 attempts. In particular, it did not
select `inspect` or `patch_exact` in the MCP arm. The automatically supplied
outline was still a real MCP call. As a result, this trial tests a forced routing
policy and expanded tool menu, not autonomous use of MCP or SlopGate's complete
test-and-repair workflow. The released `inspect` tool only returns outlines on
request; it does not automatically prefill them as this experimental harness did.
The 160 appended helper functions per source are
artificial context; cases are previously used exercises, not production issues or
a fresh holdout. A single attempt per arm does not establish variance or causation.

The entire Rust workspace suite passed 147 tests; its output is in
[cargo-tests.log](cargo-tests.log). The 16 offline paired-harness tests passed.
All 95 OpenCode plugin tests passed; see [node-tests.log](node-tests.log).
The release executable also passed the quick self-test, five protocol checks and
the exploratory edit-handoff check; that record is in
`target/quick-exploration-bc581817/summary.json`.

## Separate OpenCode scoped-repair comparison

The existing `tests/live/paired/nvidia_trial.py` harness ran five additional
matched pairs with the same hosted model and executable. Both arms started with
identical task text and fixture files. The MCP arm used OpenCode's scoped repair
plugin and its staged public-test checks; the native arm used OpenCode file tools.
The same independent WASI grader checked the final saved source. This is a
different workflow and is not combined with the 12-pair outline results.
[opencode-results.json](opencode-results.json) contains all independent grades;
[opencode-calibration.json](opencode-calibration.json) records tool-call
calibration. The original client event traces are in
`target/repair-20261223-2344/nvidia-nim-client-exploration-20261224/`.

| Case | Native | Scoped MCP | Observation |
| --- | --- | --- | --- |
| ribbon_sink | PASS | FAIL | Three staged proposals still failed public checks; the MCP arm stopped without saving a change. |
| claim_desk | PASS | FAIL | A submitted replacement had invalid indentation; an identical retry was stopped and no edit was saved. |
| dispatch_lane | PASS | PASS | MCP applied two suggestions and reported public checks passed. |
| pair_meter | FAIL | PASS | Native failed public undo behavior and reserved state checks; MCP's final candidate passed both. |
| roster | PASS | PASS | Both saved candidates passed independent public and reserved checks. |

Native passed 4/5 and scoped MCP passed 3/5. Both passed two cases, native alone
passed two, and MCP alone passed one. Median elapsed times were 12.25 seconds
native and 38.66 seconds MCP; these include client and provider overhead and are
not general latency estimates. MCP's reported public verification is separate
from independent grading. Safe rejection of an invalid or still-failing proposal
is useful, but leaving the broken source unchanged is not a successful repair.

The five scoped cases overlap the larger experiment and earlier development
fixtures. These results do not isolate the new outline feature. Tool restrictions,
staging and the model's choices all contribute; one run is not enough to
establish which component caused an outcome. Script hashes are recorded in
[script-hashes.json](script-hashes.json).

Reproduce the hosted trial with
`python tests/live/paired/exploration_trial.py --out NEW_DIRECTORY` and generate
the summary with `python tests/live/paired/exploration_report.py NEW_DIRECTORY/results.json --out NEW_REPORT`.
The former requires an NVIDIA credential and makes hosted model calls. Traces and
results are written after every attempt; a provider failure leaves remaining work
unscored.
