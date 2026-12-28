# Independent checks in SlopGate 1.2.0-rc.1

Use the full MCP catalog or call `probe` with `{"kind":"specialist","target":"list"}`
in compact mode. Repeat with a tool name as the target to expose it.
The six-tool repair profile stays restricted. The full catalog uses the three
former alias slots. Existing calls to the aliases still work.

## Configure independent acceptance

1. Run `slopgate init` in the project. Copy the generated policy to an operator-controlled
   file outside the workspace. Set the server's `SLOPGATE_POLICY` to its absolute path.
2. Before starting the task, put reviewed tests in indexed project files. Pin each test
   and its trusted fixtures. On PowerShell, use
   `(Get-FileHash checks/test_oracle.py -Algorithm SHA256).Hash.ToLowerInvariant()`.
   Merge these fields into the external policy, replacing the placeholder with that digest.

```json
{
  "allowed_commands": [
    ["python","-m","unittest","discover","-s","tests"],
    ["python","-m","unittest","discover","-s","checks"]
  ],
  "acceptance_tests": [{
    "requirements": ["refund"],
    "argv": ["python","-m","unittest","discover","-s","checks"],
    "files": {"checks/test_oracle.py": "<64 hex digits>"},
    "cases": ["test_oracle.Contract.test_units"]
  }]
}
```

3. Restart the server. In `begin_task`, supply the exact requirement labels
   from the external policy in `requirements`. Include the editable regression
   command in `required_suites` and enable `strict_repair` for regression replay.
   Keep the independent tests separate from the editable suite.
4. After editing, run the regression command with `run_smart`, then call
   `check_acceptance` with `{}`, `verify_slop` and `finish_task`. A configured
   suite needs fresh passing evidence on the final tree. Missing case IDs, skipped
   tests and changes to pinned files prevent acceptance. Without an independent
   policy, the check returns `UNVERIFIED` and the normal completion rules remain.

The operator decides which tests cover each requirement. A passing test cannot
establish complete coverage of prose. Tests run locally with the server's permissions.
Keep the runner, imports and workspace trusted. The copies used for challenges
provide file separation only. They do not sandbox test code.

## Review calls

| Call | Interpretation |
| --- | --- |
| `challenge_tests {"path":"units.py","example":3,"argv":["python","-m","unittest","discover","-s","tests"]}` | Tries simple alternatives for a single-argument Python or JavaScript integer expression. Use `function` to select a name. Compare the returned input with the requirement before adding an assertion. Runs create no completion evidence. |
| `check_callers {}` | Call after changing an API captured by `begin_task`. Inspect Python keyword callers, relative JS/TS imports, removed exports and argument counts. Arity changes can be advisory. Dynamic dispatch and full type checking remain outside coverage. |
| `probe {"kind":"lifecycle","target":"Actor.cs"}` | Checks source patterns for Unity subscriptions, Godot signals and Three.js disposal or loop cleanup. Follow up in the engine for indirect ownership and runtime behavior. |
| `probe {"kind":"client_health","target":"88777e3b9b66","sample":"2025-11-25"}` | Compares the running executable and negotiated protocol. Use a minimum semantic version or 12 to 64 SHA-256 digits. Without a target the server inventories capabilities and reports `build_compared:false`. |

## Reproduce the trial

Run `python tests/specialists.py --all --binary target/release/slopgate.exe --out target/trial.json`.
CI runs a smaller sample on each native platform. The [full trial](specialists.json)
used 15 formulas in Python and JavaScript. All 60 submissions passed their public
example. Trusted examples accepted 30 correct implementations and rejected 30
partial ones. Two correct programs with missing expected test IDs were unverified.
Both languages let `x + 3` and `6` survive a single doubling example at 3.
Testing zero detected both alternatives. This controlled sample measures the
supplied examples and gives no general accuracy estimate.

See [release stages](validation.json), [Rust tests](rust.json), [client profiles](automatic.json),
[project checks](project.json), [completion controls](completion.json), [replay controls](replay.json),
[assistance](assistance.json) and [two timing samples per build](cost.json).
