# Scoped Python repairs with SlopGate and OpenCode 2

Use this mode when you know the Python module, the file describing its contract, and a caller or public test. Start a fresh build session per repair. It can change several functions or methods in that one module. It cannot add a new class, change an interface, or repair a project spread over multiple modules. Use the regular workflow for those jobs.

## Start one session

Run the example in a trusted disposable checkout. Set the three project-relative paths first. The plugin reads all three files into the model context. Choose files suitable for the configured provider. A normal OpenCode profile can load additional configuration and plugins. Use a dedicated profile with no other SlopGate registrations to avoid duplicate hooks.

~~~powershell
$repo = 'D:\Projects\MCP\CodeGates MCP'
$exe = Join-Path $repo 'target\release\slopgate.exe'
$plugin = (Join-Path $repo 'install\opencode-v2').Replace('\','/')
$task = @{
  target = 'meter.py'
  contract = 'API.md'
  caller = 'check_api.py'
  symbols = @('Meter.add')
}
# Disable automatic discovery if this project should never run its approved suite.
# $task.autoVerify = $false
# An explicit command takes precedence and runs project code after each saved edit.
# $task.publicArgv = @('python','-m','unittest','check_api')
# Opt in when a trusted external policy lists the full public test command.
# $task.stage = $true
# $task.suggestions = $true
# $task.stepwise = $true
# For a test that requires several dependent changes in the same file.
# $task.linkedEdits = $true
# Alternatively, let the plugin select the proposal or manual editor.
# $task.autoRepair = $true
# Optional for a trusted workspace when the model also needs the built-in reader.
# $task.nativeRead = $true
$cfg = @{
  plugins = @($plugin)
  mcp = @{servers = @{slopgate = @{
    type = 'local'
    command = @($exe,'--root',(Get-Location).Path,'serve')
    environment = @{SLOPGATE_PROFILE='general'}
    codemode = $false
  }}}
}
$savedTask = $env:SLOPGATE_SCOPED_TASK
$savedCfg = $env:OPENCODE_CONFIG_CONTENT
try {
  $env:SLOPGATE_SCOPED_TASK = ConvertTo-Json -InputObject $task -Depth 10 -Compress
  $env:OPENCODE_CONFIG_CONTENT = ConvertTo-Json -InputObject $cfg -Depth 10 -Compress
  opencode run --standalone --agent build 'Repair the meter according to the contract. Preserve passing behavior.'
} finally {
  $env:SLOPGATE_SCOPED_TASK = $savedTask
  $env:OPENCODE_CONFIG_CONTENT = $savedCfg
}
~~~

Use the release binary and plugin from the same build. For an extracted RC2 archive, use `slopgate.exe` and `opencode-v2` in the extraction directory. Leave `SLOPGATE_SCOPED_TASK` unset for the standard OpenCode workflow.

### Noninteractive runs and recovery

The RC2 launcher starts OpenCode 2 with the named model and returns a JSON summary. Choose a project you trust. The configured provider receives the repair context and may charge for each session. Use the example task above, an external policy approving the exact suite, and paths outside the project for both JSON files.

~~~powershell
$task.stage = $true
$task.autoRepair = $true
$task.publicArgv = @('python','-m','unittest','check_api')
$task.contextTokens = 8192
$taskFile = Join-Path $env:TEMP 'meter-task.json'
$task | ConvertTo-Json -Depth 10 | Set-Content -Encoding utf8 -LiteralPath $taskFile
python -I "$repo\install\scoped_run.py" . $taskFile --policy 'C:\trusted\policy.json' --model 'provider/model' --prompt 'Repair the meter according to API.md'
~~~

With a packaged copy, pass the path to `scoped_run.py` beside the executable. For small models, `contextTokens` at 8,192 or below shortens hints and presents an apply or decline decision first. It does not change the provider's token limit. If OpenCode compacts before making a call, `--no-auto-compaction` disables automatic compaction for just this run. The request must still fit the model context. With a larger context, a manual edit is available on the first offer. A repeated offer limits the next step to a decision. Declining opens the manual editor.

The default is one session. Add `--retry-unused` to permit one extra session only for an unchanged, unused proposal. A fresh session must select its own current proposal. No prose is executed. Equal concurrent requests share a result. Conflicting edits wait for the first result and require a new decision. Supply related changes in one call using `also`.

Only `verified` exits with zero. That means the configured public checks passed on the saved version and the pinned files still match. Separate acceptance or hidden checks may still fail. The launcher records the proposal ID, hashes, usage and outcome. It distinguishes unused proposals, manual approval requests, no action, invalid edits, failed staging, unverified saves and client or provider interruptions. Review saved files even on a nonzero exit. Missing or stale evidence cannot establish a pass.

## Test before writing

Set `stage = $true` to run proposed edits in temporary project copies. The policy must be outside the workspace and list the exact unittest or pytest command under `allowed_commands`. Pass the policy path through the server's `SLOPGATE_POLICY` environment setting. Use `publicArgv` to select the full suite if several commands are approved. Any required suites must agree with that command. Staging does not support a separate generated suite or a custom verification callback.

The server takes a fresh snapshot, checks pinned input hashes, reproduces a failing baseline and compares test identities. A complete passing candidate must pass twice before the original file can change. SlopGate checks the target hash again at the write. The plugin still verifies the saved version. Changes in the environment can make this last check fail, so inspect its result. Staging creates disposable copies of up to 4,096 indexed files totalling at most 64 MiB. It does not isolate processes from the host. Use only trusted test commands and code or configure the offline sandbox with `requireIsolation = $true`.

If some failures disappear without regressions on two runs, the plugin carries the proposed edits forward in session memory. The file stays unchanged. Use original line numbers and supply only the next change. The plugin combines disjoint edits, and a new edit to exactly the same range supersedes the earlier one. Start a new session to discard the draft. On multi-method tasks tackle one incorrect state transition at a time. Omit unchanged lines.

When a failure points at an existing draft, revise that same method or exact original range. A reported state-changing method and a direct local helper can appear as leads; they come from bounded runtime diagnostics and a static call graph, respectively. They do not establish the cause or widen the editable scope.

The session stops after three attempts without measured progress, with an absolute limit of six edit requests. A retained draft resets the stall count only when the reproduced checks report a newly fixed case or a lower failure count; an unmeasured improvement does not reset it. These limits do not make an unsaved draft a passing repair.

### Automatic selection and coordinated edits

With `autoRepair`, named files are enough to start. The plugin reads the target, contract and caller once. It skips the initial symbol probe unless you supply a trace, graph files, focused checks, a hint budget or `navigation: true`. Set `navigation: false` to suppress even that initial probe. A failed saved check can still trigger focused diagnostics. Simple multi-function repairs can proceed straight to staging. Stateful checks and ordered proposals can still use an early diagnostic. Staging always reproduces the baseline.

An optional native reader stays hidden on the first automatic turn when no helper files were requested. After an attempt, `nativeRead: true` makes the scoped reader available for missing details. On compatible servers, freshness checks use `inspect` with `versions_only: true`, `full: true` and up to two additional paths in `also`. They check every current hash and redaction flag without resending source.

If coordinated methods fail separately, send them together in `also`. For an automatic linked repair the most recent discarded batch can also be selected explicitly. For example, after a failed edit to `Box.put` with retry ID 1, submit `{"retryFrom":1,"method":"Box.take","body":"return self.n"}`. This stages both changes. An exact replacement of a range supersedes its previous edit. Omit `retryFrom` to build on the retained improvements instead. IDs expire on the next staging result or file refresh. Reusing a batch still requires all scope, size, approval and verification checks. If the tool reports an ambiguous range, use just the exact method name for a whole body or just line numbers for a statement.

Set `stage = $true` and `autoRepair = $true`. Omit `batch`. The plugin enables stepwise repair and linked edits. It looks for a unique example-based repair for each of up to six selected plain functions. If any function lacks a supported repair, the plugin leaves that group to the model. For classes it can offer an ordered-collection plan when a failing test and the contract support one. Set `suggestions` or `orderedSuggestions` to false to disable the respective search.

The model can choose the proposal by ID or submit a manual alternative directly. A rejected suggestion returns to manual editing. No proposal changes a file on its own. For a whole method, `patch_lines` accepts its exact editable name in place of a line range. Supply only the body. Use `also` for up to five related edits in the same call. To approve a large change in that call, include a specific 12–320 character `reason`. Without it, the tool requests separate approval as usual.

For compatibility with model clients, a body explicitly appended to the exact method name after a `body>` or `<body>` delimiter can be recovered when no separate `body` was supplied. Prefer the separate fields. The same method selection, syntax checks, staging and hash guards still apply.

~~~json
{
  "method": "Queue.take",
  "body": "if self.items:\n    return self.items.pop(0)",
  "also": [{"method": "Queue.peek", "body": "return self.items[0] if self.items else None"}],
  "reason": "Both operations must return the oldest remaining item and handle an empty queue."
}
~~~

All edits still use the inspected body ranges and hashes. After a failed attempt, the plugin keeps the previous draft if any previously reported fix disappears or the failure count fails to decrease. The server reports up to eight fixed IDs, so a long list may conservatively prevent a draft update. A complete passing change is still checked twice in fresh copies before writing.

### Generate checks for interacting conditions

Copy [behavior_cases.py](../install/behavior_cases.py) into the project. Put the following public adapter in `check_behavior.py` for a single-slot box with `put`, `lock`, `value` and `locked`. Adjust the adapter to match your contract. Define the expected behavior independently of the code being repaired.

~~~python
from box import Box
from behavior_cases import interaction_suite, raised, returned

def transition(state, action):
    value, locked = state
    if action == "lock":
        return (value, True), returned(None)
    if locked:
        return state, raised(RuntimeError, "locked")
    if value is not None:
        return state, raised(OverflowError, action)
    return (action, False), returned(None)

Interactions = interaction_suite(
    host=__name__, make=Box, initial=(None, False), model=lambda: transition,
    observe=lambda box: (box.value, box.locked),
    apply=lambda box, op: box.lock() if op == "lock" else box.put(op),
    alphabet=(3, "lock"), prefixes=((), (4, "lock")), recovery=(5,),
    trace_calls=True)
~~~

This generates eight separately named tests. Each starts with a fresh object and oracle, tries every ordered pair including repeats after each setup, then attempts another write. Each step checks the exact return or exception class and arguments, plus observable state. Include fields needed to spot unintended mutations. Use public data suitable for diagnostics. Bounds are eight operations to choose from, eight setups of up to eight actions each, four recovery steps and 256 paths in total.

Approve the exact combined command in the trusted external policy and configure the same command in the task.

~~~powershell
$task.stage = $true
$task.autoRepair = $true
$task.publicArgv = @('python','-m','unittest','check_api','check_behavior')
$task.behaviorModule = 'check_behavior'
~~~

The optional module setting requires a separate top-level Python module in the explicit unittest list and pins its file alongside the task inputs. The plugin keeps it out of the editable scope. Use a trusted suite and check test discovery before deployment. The module name alone cannot guarantee adequate coverage. Without an adapter, automatic selection uses the existing approved tests.

With `trace_calls=True`, failures include the operation number, method and most recent observed state change when available. The helper leaves an existing Python profiler alone. The plugin highlights methods that write fields read at the failure. These are leads to inspect. For a unique pair of adjacent exception guards in the wrong order, it can offer a swap using only the existing source. Set `guardSuggestions = $false` to disable that proposal. Acceptance still needs an explicit selection and staged verification.

### Suggestions for small functions

With staging enabled, set `suggestions = $true` and select a single plain function. The plugin reads literal `self.assertEqual(function(...), expected)` examples from the caller. It handles a bounded subset of Python integers, booleans, text and flat lists with simple return statements and branches. It tries at most 128 alternative expressions or pairs of edits. Each changed site needs at least two distinct observed inputs, and the smallest matching edit set must be unique. If those conditions fail, use `patch_lines` as usual.

The interpreter handles parentheses, integer rounding, `abs`, `min`, `max`, `sum`, `len`, numeric `sorted`, slices and selected string operations. The search can change grouping, switch between related operations and exchange short branch results. It cannot import functions from the project. Python features outside this subset, including overloaded operators and shadowed built-ins, can invalidate a prediction. Review the patch and use a representative public suite.

The model can review a proposal and invoke `apply_suggestion` with the displayed integer ID. That call can only submit the displayed changes in the same session on the inspected revision. The model cannot pass code or a test command through this tool. The search interprets a limited expression grammar in the plugin, independently of any candidate text printed by a test. The real Python checks still decide whether the candidate is saved. Matching examples cannot guarantee correctness on unseen inputs.

### One decision per turn

With staging enabled, set `stepwise = $true` to offer only `apply_suggestion` and `skip_suggestion` while a proposal is pending. Skipping exposes the manual editor without changing the file. Omit `batch` in this mode. Manual calls take one statement or contiguous range at a time, even across multiple editable methods.

If a model needs to read the source directly or confirm the saved file, `nativeRead = $true` also keeps OpenCode's built-in `read` tool available. The execution hook checks paths against the target, caller, contract and explicitly named graph files. It rejects paths that resolve to a different location, including links to other files. The native reader returns the actual disk contents and cannot see an unsaved draft. Use it only for trusted, non-sensitive files suitable for sending to the provider. SlopGate still handles all writes. Leave this option off to keep the smaller tool list.

#### Linked edits

With `stepwise` enabled, `linkedEdits = $true` lets the model include up to five dependent changes in the same `patch_lines` call. Use this when changing one method alone cannot make any public test pass. For example, a lookup may need to return an object while its caller needs to start reading a field on that object.

~~~json
{
  "line": 8,
  "body": "return self.items.pop(key)",
  "also": [
    {"line": 17, "body": "return store.take(key).value"}
  ]
}
~~~

Use the original line numbers and omit unchanged statements. Start each replacement without indentation, with nested lines indented relative to it. The plugin also recognizes a pasted block that retains the original indentation on every line, or on the continuation lines of a simple assignment or block header. Mixed indentation, multiline strings and explicit line continuations are excluded from this normalization. The usual scope, overlap, size and verification checks apply to the combined change. Replacing an entire multiline method still requires a separate approval with a reason.

Public tests alone can miss interactions between otherwise correct behaviors. For stateful APIs, include sequences that trigger two guards at once, check the exact exception and verify that rejection leaves the object unchanged.

For a multi-method task, this option also runs an initial approved check when you have supplied no failure trace. If SlopGate can match the failing test to a unique caller and likely methods, it shows that test and a suggested starting method. It can advance to the next method when a staged draft fixes a test. The suggested path is a static hint. The original source, scope and full public checks remain authoritative. A test runner that groups all assertions under one test ID cannot distinguish partial gains within that test.

For a sandboxed suite, expose each guest test through its own host test ID. The [paired WASI bridge](../tests/live/paired/public_bridge.py) shows how to check the complete result set and reproduce each failure before attaching call and state diagnostics. For a matching call in the failing test, stepwise mode gives that method priority over setup calls. A rejected draft that introduces a new failure leaves the prior objective in place.

#### Experimental ordered collections

Set `orderedSuggestions = $true` with `stage` and `stepwise` for a class backed by a single list of pairs. The contract must describe insertion or arrival order, and a failing check must identify an affected method. The plugin recognizes a few common operations, including removing a priority item without reordering the survivors, checking duplicates before mutation and producing sorted views of a list. A proposed plan can span several methods on the same class. Review the entire plan, especially tie handling, exception behavior and preservation of state after rejected calls. These plans are heuristics and have no claim of matching the tests before execution. Whole multiline replacements still require a reason through `approve_large_refactor`. Skipping a proposal leaves the file untouched.

## How editing works

The plugin reads the target, contract and caller. Each is limited to three inspection pages. It stops on incomplete, redacted or conflicting input. With a public Python traceback in `trace`, the repair probe highlights failing and previously passing assertions. Otherwise a symbol probe looks for possible callers of a directly mentioned function or the first editable symbol. The model also sees the caller and contract in full. Attribute names and call names can match unrelated objects. Treat these links as leads.

Under **Static hints**, a line such as `Failed test_public L4 -> total -> price -> adjust` suggests how the check on line 4 might reach the editable function `adjust`. The plugin follows up to three calls from the symbols mentioned by a check and shows a shortest path to an editable body when it finds one. It combines probe results with call graphs from supported servers. The path does not establish which calls actually ran or expand the edit scope.

The plugin gives priority to a failing check and a check reported as passing (`Preserve`). A symbol probe can also show a possible caller and direct calls with line numbers. The plugin shows at most seven hint rows of 160 characters each. `[partial]` flags incomplete or shortened hints. The default hint budget falls from 1,200 to 680 characters once the numbered target, caller and contract together exceed 4,000 characters, then to 360 above 8,000. Set `hintBudget` from 360 to 1,200 for a particular model. This limits the static hints only. The full task files still need to fit the model's context.

The model receives the current source once per turn. A dash beside a line means it cannot serve as a starting line. SlopGate indexes bodies from their first executable statement and preserves the header and leading docstring. Omit `symbols` for the default list of outer functions and methods. Prefer a short explicit list.

When `symbols` selects one function, the default `patch_lines` input has two required fields. The plugin supplies the preservation rule from the selected caller and contract. For example, if line 12 increments the counter by one regardless of the requested amount, submit the complete corrected statement.

~~~json
{"line":12,"body":"self.count += amount"}
~~~

Use `batch: true` in the launcher task to submit several disjoint edits together. Batch mode is the default when `symbols` is absent or lists multiple functions. Use `batch: false` to keep the simpler input across multiple functions. Batches require an explicit preservation list.

~~~json
{
  "invariants_to_preserve": ["Rejected amounts leave the count unchanged"],
  "edits": [{"line":12,"body":"self.count += amount"}]
}
~~~

- Each `line` is one-based. Optional `end` is inclusive. Start the replacement at column zero and indent nested lines relative to it. A change to a compound statement's whole suite needs its complete original range. A condition-only change can replace the header line.
- The plugin infers the owner only when a single allowed function contains the range. Use batch mode and include the exact `symbol` for nested bodies. A conflicting explicit symbol is rejected. Direct `patch_exact` clients can also omit the symbol for unique ranges and still need `invariants_to_preserve`.
- The plugin supplies the file version and calls `patch_exact` with `path`, `expected_hash` and the batch under `scoped`. Rust checks disjoint ranges, original boundaries and declarations. Ruff parses the complete candidate before the write, including indentation that tree-sitter may recover. Parsing does not execute the code or establish runtime correctness.
- A batch costs the sum of removed and supplied lines across all ranges. More than 30 lines or replacement of an entire multiline body pauses the write. The model can submit a narrower edit or call `approve_large_refactor` with a concrete `reason`. This applies only the pending proposal at its original hash. The model supplies that justification itself. Direct MCP clients supply `scoped.refactor_reason` for this exception. The absolute limit is 120 lines and 12 disjoint edits. General editing tools stay available outside scoped sessions.
- The model can make up to three ordinary attempts. An identical rejected request on the same version stops the loop. A pending oversized request consumes no ordinary attempt until approved. Six requests including approvals end the session. After a failed save or check, review the working copy. A saved candidate can remain on disk after verification fails.

## Cross-file impact and focused checks

The plugin can follow statically named Python calls through up to four read-only helper modules. Supply project-relative paths in `graphFiles`. Imports never authorize extra reads. A project's module names must match its paths relative to the MCP root. For example, `pkg/bridge.py` corresponds to `pkg.bridge`. Aliases and relative imports are supported. Dynamic calls, shadowed names, re-exports and partial pages can leave gaps. The plugin passes through relevant helper names in paths and keeps helper source out of the model prompt.

Add these optional settings to the launcher task before converting it to JSON. In this example, `check_api.py` contains `MeterTests.test_increment`, which reaches the target through `pkg/bridge.py`.

~~~powershell
$task.graphFiles = @('pkg/bridge.py')
$task.hintBudget = 360
$task.publicArgv = @('python', '-m', 'unittest', 'check_api')
$task.focusedChecks = @(
  @{
    case = 'MeterTests.test_increment'
    argv = @('python', '-m', 'unittest', 'check_api.MeterTests.test_increment')
  }
)
~~~

After a save, the plugin checks which caller tests could reach the functions actually edited. It reports up to four affected case names. If configured, it runs the first matching focused check before the public suite. Each of up to 32 distinct case names maps to an exact launcher command. Both commands must be permitted by server policy. The plugin never constructs arguments from source text. A failing focused check stops the attempt early. A successful one still requires the full public suite and any configured generated suite. No match runs the usual suites directly.

For direct MCP use, request `inspect` with `{"path":"pkg/bridge.py","full":true,"call_graph":true}`. Each edge has a local owner in `from`, a module-qualified destination in `to` and a one-based call line. The graph contains at most 64 edges and examines at most 256 calls. Redacted, truncated or unparseable pages return an empty partial graph. The plugin caches one index per selected path and file hash. It replaces changed entries and verifies file hashes independently of that cache. Servers without `call_graph` can still use probe-based hints and focused checks. Explicit `graphFiles` requires the updated server.

## Verification and tracing

After a save, the plugin automatically runs a single approved Python unittest or pytest command from a trusted external policy. This executes changed project code. Use trusted disposable projects or require isolation. Automatic selection requires one exact command, no command patterns and no other required suites. Workspace policy, project files and model input cannot supply this approval. The server includes the command in full Python inspection results, so keep secrets out of command arguments. Use `autoVerify: false` to disable discovery. An explicit `publicArgv` still runs subject to the server policy. Policies with multiple commands need explicit selection. Generated checks still require explicit `publicArgv` and `propertyArgv`.

If the first proposal repeats existing code or tries to replace a block header with a return, the plugin can run the same approved public suite once to show the current assertion failure. That diagnostic preserves the same version and isolation checks. It never counts as verification of a repair. No model-supplied command is accepted. A passing test suite may still miss unnecessary edits or uncovered inputs.

Without a verifier, a save is **unverified**. With `publicArgv`, a pass requires the fixed public suite through `run_smart`. A passing receipt needs a recognized test outcome, a positive executed count and no skipped or failed tests. If configured, the generated suite must also pass. Verification compares the target, caller, contract and selected helper hashes before and after execution. A failed assertion returns focused feedback for another edit. An unavailable check allows one `verify_patch` retry on that version. Neither exhausted attempts nor a diagnostic trace earns a pass. The plugin controls its own verification status. A model can still end a conversation prematurely.

**Isolation matters.** A fixed command still executes changed project code. Use public-only native execution exclusively in a trusted disposable checkout. For required isolation, set `requireIsolation` to true. Configuring `propertyArgv` requires isolation for both suites. `traceArgv` always requires isolation. These paths require a Linux server with `/usr/bin/bwrap`, a system runtime under `/usr`, project policy `runner_backend` set to `bubblewrap`, and permitted offline commands. They refuse native Windows execution. Ensure all project inputs are included in the sandbox snapshot.

## Trace public examples and test variations

For a pure synchronous Python function, copy the bundled `slopgate_examples.py` into a trusted test project. Put the following test in the public suite. Choose inputs and outputs suitable for the model. The helper reports the failing call, executed line numbers and contrasting expected results. It does not dump local variables.

~~~python
import unittest
from pricing import discount
from slopgate_examples import check_examples

def more_prices(args, expected):
    price, member = args
    # The contract gives members a fixed discount with no thresholds.
    for delta in (1, 10):
        yield (price + delta, member), expected + delta

class PricingExamples(unittest.TestCase):
    def test_discount(self):
        check_examples(discount, [((20, True), 15), ((20, False), 20)],
                       vary=more_prices)
~~~

Here a member price of 21 must give 16. A hardcoded 15 passes the original member example and fails this variation. Supply a deterministic variation rule that follows from your own contract. The helper uses no private grading data and never derives expectations from the implementation. It compares both type and value. Provide 1 to 16 seed pairs, up to three variations per seed, and at most eight positional arguments. Values can be booleans, `None` or integers with magnitude below 2⁵³. Duplicate inputs are checked once and conflicting expectations are rejected.

Set `$task.traceExamples = $true` before converting the launcher task to JSON. Use a public command permitted by the server policy, such as `$task.publicArgv = @('python','-m','unittest','check_api')`. Put the example test in that suite and emit one report per selected symbol. Output capture must allow the report through on both failure and success. Run in a disposable trusted checkout or require isolation. This option runs the approved suite once **before editing**. It defaults to off. Verification still requires a fresh passing suite on the saved version.

The plugin validates the file hash, symbol and line numbers. It uses the first failing example and up to two contrasts. For a single return edit, it rejects an integer, boolean or `None` literal that contradicts a recorded result on that line. It redirects attempts to change an unexecuted return or replace the branch header with a return. Wider edits still need runtime verification. Trace data cannot grant a pass. A missing trace, a stale hash or a change to the number of examples for a previously traced function prevents a verified pass.

For simple, single-line return expressions the helper also checks a small set of possible corrections against the observed arguments and expected results. It can suggest another parameter, an arithmetic operator change, reversed subtraction or an inverted equality comparison. It needs at least two different inputs on the same line and exactly one matching candidate among the alternatives it considered. The plugin presents a proposed `patch_lines` request. It does not submit it or alter a requested line automatically. A suggestion can fit all current examples and still fail elsewhere, especially when variables were reassigned earlier in the function. Keep independent tests for the broader contract.

The helper temporarily uses Python's per-thread trace hook. Avoid running alongside coverage or a debugger. Use functions whose source matches the file on disk. Decorated functions, generators, asynchronous calls, native extensions and multi-threaded behavior are outside this mode. The trace is bounded to the first 12 executed lines and the return site.

## Project-defined sequence checks

Copy the supplied `slopgate_sequences.py` from the install directory into the project alongside a public adapter. The adapter defines observable state and an independent rule for expected behavior. Include only public data suitable for model output. The natural-language preservation list guides the model. It does not generate trustworthy expected values by itself.

For example, suppose a meter starts at zero, accepts increments from 0 through 5, and silently ignores all others. A project could supply this `meter_properties.py` file.

~~~python
import unittest
from meter import Meter
from slopgate_sequences import boundaries, check_sequences, trace_sequence

def apply(meter, amount):
    meter.add(amount)

def snapshot(meter):
    return {"count": meter.count}

def expected(history):
    return {"count": sum(x for x in history if 0 <= x <= 5)}

class MeterProperties(unittest.TestCase):
    def test_transitions(self):
        check_sequences(Meter, boundaries(0, 5), apply, snapshot, expected)

if __name__ == "__main__":
    trace_sequence(Meter, [2, -1, 3, 0], apply, snapshot)
~~~

The helper starts fresh instances for empty input, individual operations, every ordered pair including duplicates, each A-B-A sequence, and longer forward and reverse paths. Supply one to eight representative operations. Every prefix is compared with the reference rule. A mismatch reports the failing prefix, recent state changes and expected versus observed values. This is bounded deterministic coverage. It cannot establish arbitrary invariants or discover every sequence.

On the isolated server, these scoped task settings enable the two suites and the optional trace.

~~~json
{
  "target": "meter.py",
  "contract": "API.md",
  "caller": "check_api.py",
  "symbols": ["Meter.add"],
  "publicArgv": ["python3", "-m", "unittest", "check_api"],
  "propertyArgv": ["python3", "-m", "unittest", "meter_properties"],
  "traceArgv": ["python3", "meter_properties.py"]
}
~~~

The diagnostic tool `trace_sequence` can invoke only the configured sequence, once per file version. It cannot select another command. Keep the adapter and all assertions outside the editable module. No reserved grading cases are needed.

See the [v4/v5 run review](SCOPED_RUN_REVIEW.md) for the evidence behind these changes.
