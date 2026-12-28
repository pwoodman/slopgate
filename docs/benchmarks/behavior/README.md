# Behavioral verification in SlopGate 1.4.0-rc.1

Use the normal MCP profile. Run `probe {"kind":"specialist","target":"list"}`,
then `probe {"kind":"specialist","target":"challenge_capability"}` to expose a tool.
Repeat for each tool needed and follow the `tools/list` cursor. The default pages
remain 10 compact, 20 compatibility and six restricted repair tools. For clients
that cannot refresh a catalog, call the specialist by name if the host permits it.

## Test a knockout without changing policy

Start with a trusted local Python or JavaScript project. Use a permitted command.
For example, given a Python module with a function called double and an existing
unittest suite, call `challenge_capability` with the following input.

```json
{
  "path": "api.py",
  "function": "double",
  "argv": ["python","-m","unittest","discover","-s","tests"]
}
```

Three green controls must agree on test IDs and execution identity. The tool
uses two fresh copies to replace the selected body with a return of None or
null. It preserves the declaration and arguments. A repeatable assertion failure
with the same case set is DETECTED. A surviving knockout is WEAK. A crash, changed
test selection or skip cannot prove detection. Passing this check demonstrates
sensitivity to one specific fault. It cannot establish general test adequacy.
Public trials never satisfy the completion gate. Use `check_test_stability` with
just the argv to run the controls alone.

## Freeze a private contract

An operator supplies the requirements, private checks, approved changes and any
budgets. A normal workspace policy cannot authorize these private checks.
Existing projects keep their previous gates until an external policy enables
capabilities.

1. Run `slopgate init` and copy the generated policy outside the project.
2. Place a verifier outside the workspace. For a Python module implementing
   `def double(x=2): return x * 2`, a minimal verifier follows.

```python
import json
import unittest
from pathlib import Path
from api import double

class Contract(unittest.TestCase):
    def test_private(self):
        self.assertEqual(double(3), 6)
        observed = dict(outputs=[double(0), double(3)],
                        defaults={"x": double.__defaults__[0]}, exceptions=[])
        Path("behavior.json").write_text(json.dumps(observed), encoding="utf8")
```

3. Merge the fields below into the external policy. Use the absolute verifier
   path for your OS. Replace the placeholder with the actual SHA-256 of its
   bytes. On Windows use `(Get-FileHash -Algorithm SHA256 C:/operator/pricing.py).Hash`.
   Keep all required public commands in the allowlist.

```json
{
  "allowed_commands": [
    ["python","-m","unittest","discover","-s","tests"],
    ["python","-m","unittest","test_behavior"]
  ],
  "capabilities": [{
    "name": "pricing",
    "path": "api.py",
    "function": "double",
    "requires": [],
    "verifier": "C:/operator/pricing.py",
    "sha256": "<64 hex digits>",
    "argv": ["python","-m","unittest","test_behavior"],
    "cases": ["test_behavior.Contract.test_private"],
    "max_ms": 30000
  }]
}
```

4. Set `SLOPGATE_POLICY` to that external policy and restart SlopGate. Start a
   task with `begin_task`, including the public regression suite in
   `required_suites`. Call `capture_behavior {}` before any edit. All configured
   capabilities must pass repeated controls and react to their knockout.
5. Make the refactor and add or update a public regression test. Use
   `plan_repair {}` to select affected capabilities. A targeted check such as
   `verify_behavior {"capability":"pricing"}` helps diagnose changes. Three
   consecutive unsuccessful attempts on the same selection and tree prompt STOP.
6. Run `verify_behavior {}` for all capabilities. Run the public suites, plus
   `check_acceptance` if separately configured, then `verify_slop` and
   `finish_task`. Targeted or performance-only comparisons replace prior behavior
   evidence. Repeat the full check after them or any edit. The full receipt is
   bound to the frozen digest, task, tree, operator policy and result. Pin drift
   prevents completion.

### Observations and approved changes

The operator's verifier writes one UTF-8 behavior.json per green trial. Include
a nonempty outputs array, an exceptions array and a defaults object. Record
exception types and messages in deterministic order when relevant. Exclude random
IDs and timestamps. Only the hash of these three fields is retained. Expected
behavior is defined by these examples and assertions. Unexercised API paths are
outside coverage. The aggregate hash cannot identify which value changed.

The optional `approved_observation` field is an operator-approved SHA-256 of
the intended observation JSON, with keys sorted recursively and no whitespace.
It replaces the expected digest for the entire capability. Independent assertions
must still hold. Configure it before capture. Do not adopt a failing candidate's
digest without reviewing the requirement. A broken original that cannot pass
controls needs the separate [strict repair workflow](../specialists/README.md).

Node verifiers use `["node","--test","--test-reporter=tap","behavior.test.js"]`
and case IDs such as `behavior.test.js:price`. Python also supports python3.
The staged test name and behavior.json must be absent from the source tree.
Up to 16 named capabilities can use `requires` to refer to one another.

### Performance and artifacts

`check_performance` compares the median process duration of three successful
runs, including runner startup. Optional `max_ms` and `max_slowdown_percent`
set absolute and relative ceilings. The optional `max_peak_bytes` requires a
numeric `peak_bytes` from the trusted verifier. The largest reading is checked.
The server does not measure process memory independently. Set budgets using
representative workloads and account for host noise.

`verify_artifact` accepts a relative path and expected sha256 for an advisory
comparison. To enforce it, set `artifacts` in a capability to a map from
project-relative paths to approved final SHA-256 values. Files up to 64 MiB
are compared byte-for-byte via digest. JSON also has to parse. Unity assets and
binary files get digest comparison only. Generate artifacts separately.

## Scope and simplification

| Tool | Purpose |
| --- | --- |
| capability_map | Connect operator-defined features, dependencies and private case counts. Other indexed symbols are candidates with file-level imports and test links. |
| find_coverage_gaps | Challenge configured capabilities. Inferred candidates without declared coverage remain unverified. |
| audit_scope | Inspect missing implementations, unresolved relative imports, declared dependencies and callers outside the selected path. |
| check_redundancy | Find identical function bodies and simple pass-through wrappers. Review public names and side effects before editing. Rerun the frozen contract after reducing code. |
| export_knowledge | Save one scoped page and tree digest in .slopgate/knowledge.json. The next export replaces that file. No hidden checks are exported. |

Use `path` or `capability` to narrow a map, scope audit, redundancy review or
export. Pagination starts at one and returns at most 12 rows. Static links can
miss dynamic imports and indirect calls. Redundancy prompts never delete code.

## Trust boundary and tests

The external verifier is hash-checked and staged in disposable directories with
indexed inputs. Its source, private assertion details and raw logs are withheld
from MCP responses. Local filesystem access still matters. The test and project
code share a process or execution environment. Disposable copies cannot isolate
hostile code or hide files from a user with the same OS permissions. Use a
separate trusted runner for adversarial projects. Trial inputs are limited to
4,096 indexed files and 64 MiB, each process to 30 seconds or the lower policy
timeout. Ignored dependencies may need a separately provisioned environment.

Run `python tests/behavior.py --binary target/release/slopgate.exe --out target/behavior.json`
for [behavior checks](behavior.json). The [ledger](ledger.json) also covers
[Rust](rust.json), [eight validation stages](validation.json), [client profiles](automatic.json),
[project checks](project.json), [specialist trials](specialists.json), [assistance](assistance.json),
[completion](completion.json), [replay](replay.json) and [cost samples](cost.json).
