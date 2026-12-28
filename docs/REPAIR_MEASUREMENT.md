# Repair and measurement

## Locate the behavior

After reproducing a failing Python test with `run_smart`, send its traceback in a repair probe.

```json
{
  "kind": "repair",
  "target": "api.py",
  "caller": "tests/test_api.py",
  "sample": "  File \"tests/test_api.py\", line 5, in test_boundary",
  "also": ["helpers.py"],
  "detail": "focused"
}
```

The MCP reports candidate definitions, call sites and hashes for up to three additional Python files. Review the linked callers before editing. The analysis only follows supported static bindings in the supplied files. Dynamic calls can be missing. A traceback supplies line references. It cannot authorize the server to open additional paths.

Choose `minimal` for the primary failure and a short list of hypotheses. Text-only clients default to this level when there is no proposal. Use `focused` to add excerpts and `expanded` for the larger analysis. In small task scopes the first failing run suggests likely functions. A second identical failure can add a nearby assertion or imported call. A third advises changing the hypothesis.

The optional `behavior` section links Python methods that write or observe the same `self` field, even if a sibling method never appeared in the traceback. Use these links to check the whole operation, including the return value, remaining order and state after rejection. Lines for guards and mutations are static clues. Aliases, indirect writes and dynamically selected methods can be missed.

## Evaluate a proposed repair

Start a scoped task. For a trusted project with a permitted Python unittest or pytest command, submit `patch_exact` with a qualified symbol, a complete replacement definition, the current hash, `evaluate=true` and a test argv in `run`. Put related symbol edits in `also` using their respective paths and hashes. Use the same hash for multiple definitions in one file. Duplicate symbols invalidate the bundle. Never merge conflicting definitions automatically.

An unchanged definition can accompany a real change in the same file. The response lists `unchanged_symbols`. Every file still needs a real change and all hashes must match.

The server tests the original and proposed sources in fresh copies. A strict improvement must preserve passing cases and test identities, avoid new errors and reproduce in another copy. A partial improvement lists remaining cases. If the candidate passes, up to three disposable mutations test sensitivity to inclusive limits, exception arguments, normalization, skipped state updates or ordering. The server rotates through changed files. The checks reuse the existing assertions. Equivalent changes can survive. Unrecognized expressions can produce zero checks.

| Result | Interpretation |
|---|---|
| detected | A test assertion failed after the change. Review the witness IDs. |
| survived | All tests still passed. Consider adding a focused assertion if the difference matters. |
| inconclusive | Review the reason and log ID for an error, timeout, or incomplete evidence. |

These checks run only during requested evaluation and supply diagnostic evidence. Add `verify=true` to execute the suite on the retained workspace and request the gate. Only the final gate can accept the task. A temporary project copy cannot sandbox a hostile test. Use permitted commands on trusted code.

`cargo test --no-run` reports compilation separately. It cannot supply passing test evidence. An explicit required command still needs valid evidence. Use an executing test command for required suites.

## Check stateful behavior

Use `install/behavior_cases.py` in trusted unittest suites. Supply an independent transition function from the specification, a fresh subject factory, an operation adapter and an observer of public state. For example, a FIFO with `put` and `take` can be tested with the following methods in a test module.

```python
from behavior_cases import check_sequence, operation_sequences, returned

def transition(state, action):
    if action == "take":
        return state[1:], returned(state[0] if state else None)
    return state + (action,), returned(None)

def check_fifo(test, make):
    for history in operation_sequences(("take", 8, 1, 3), seed=43):
        check_sequence(test, make, (), transition,
                       lambda q, a: q.take() if a == "take" else q.put(a),
                       lambda q: tuple(q), history)
```

Return `state, raised(ValueError, value)` for a rejected action that must preserve state. The helper checks the initial observation and each return or exception, then checks state even after an expected error. A failure includes the operation prefix. A stateful oracle must be recreated for each history. The helper cannot infer the intended semantics from implementation code.

```text
python tests/test_generalization.py
python tests/live/paired/test_sequence_retry.py
python tests/live/paired/generalization.py target/controls
python tests/live/paired/generalization.py target/paired --live --previous PREVIOUS_EXE --binary UPDATED_EXE
python tests/live/paired/generalization.py target/paired --grade-only
python tests/live/paired/order_replay.py target/paired target/order --binary UPDATED_EXE
```

The paired runner uses the local model and WASI judge from the live benchmarks. Without `--live` it checks the reference implementations and broken starters. The assisted arm adds short public histories, reports the public assertion lost on rollback and challenges apparent success with single operations, pairs and short histories. An unused second turn may repair a new public failure within the same 1,800 completion token budget. Each accepted edit must preserve earlier passes and reproduce. After freezing both arms, the runner draws a seed for longer histories, grades both on the same inputs and saves the seed, hashes, turns and logs. A new output folder with `--live --retry-from target/paired` and the original binary flags can reuse baseline submissions and unchanged first replies when testing a revised retry policy. This is a follow-up on familiar tasks.

The optional `order_replay.py` experiment uses frozen replies without another model call. When a rejected bundle fixed one assertion while breaking another, it can try reversing one comparison at a time, preserving strictness. It skips replies with more than three alternatives. A unique candidate must pass the complete public challenge suite twice before it can be retained. The script then draws a fresh evaluation seed. This experiment runs in disposable directories and never updates the user's project.

Use `targeted.py --behavior` with the original transfer study for a separate historical comparison. Its additional development assertions are excluded from the original grade. Keep all benchmark output private.

## Local counters

Launch the MCP server with `SLOPGATE_METRICS=1` to opt in. Each server creates a local `.slopgate/metrics-*.jsonl` file with up to 10,000 tool events. Remove the variable to stop collection. Delete those files to clear the history. A model hint is hashed and can still be recognizable by guessing a known name. Protect the counters like other workspace metadata.

Run `python install/metrics.py PROJECT` to group calls by version, client, model hash, tool and detail level. Review response bytes, duration, repeated failures, contract results and later test passes in the same session and task. A later pass may be a different suite. This is observational feedback for choosing improvements. It never changes gate policy, trains a model or sends data externally.

## Repeat a comparison

```text
python tests/test_upgrade.py
python tests/live/paired/test_resume.py
python tests/live/paired/coordinated.py target/controls --group all
python tests/live/paired/coordinated.py target/study --live --group regression --seeds 43 137
python tests/live/paired/coordinated.py target/study --resume --group regression --seeds 43 137
```

Use the last command only after an interruption and repeat the original model, server, layer, binary, group and seed options. An atomic checkpoint records each complete submission. Resume checks the configuration, hashes and scheduled order and skips completed trials. Keep the study directory private. Unlike the counters, the benchmark explicitly saves prompts, replies, test code and results.

The coordinated benchmark allows one additional response for a malformed bundle or a reproducible partial improvement. The client requests a corrected response. The MCP server never calls a model itself. The separate `targeted.py --bundle` experiment uses the original failed transfer inputs and shares a budget of 1,800 completion tokens across up to two responses. It can also retry a rejected public candidate, an unchanged definition or an invalid symbol name. A guard rejection leaves the source untouched. Compare this experiment separately from replaying frozen single-function replies.
