"""Expose individual, isolated guest tests to the host unittest runner.

Use only the trusted public test module to enumerate checks. The editable
implementation is never imported by the host. Trace data is diagnostic only.
"""
import ast
import re
import unittest
from types import SimpleNamespace

from coordinated_feedback import diagnostic, failures, transition
from scoped_edit import outcomes


def _evidence(judge, module, source, public, names):
    result = judge.test(module, source, public.encode(), details=True)
    states = outcomes(result, len(names))
    problems = failures(result["log"])
    failed = {k for k, v in states.items() if v != "ok"}
    if states.keys() != names or problems.keys() != failed:
        raise RuntimeError("Missing or inconsistent public guest test results")
    if not failed:
        return {}
    traced = judge.test(module, source, public.encode(), details=True,
                        trace_cases=tuple(sorted(failed)))
    # A selected test may depend on its neighbours. Never use a trace
    # unless it independently reproduced the same status and traceback.
    reproduced = (outcomes(traced, len(failed)) == {k: states[k] for k in failed}
                  and failures(traced["log"]) == problems)
    case = SimpleNamespace(name=module, public=public)
    details = {}
    for key, problem in problems.items():
        message = diagnostic(case, key, problem)
        if reproduced:
            events = traced.get("trace", {}).get(key, [])
            calls = [e for e in events if e.get("event") == "call" and e.get("public_line")]
            if calls:
                last = calls[-1]
                message += f" | Call {last['symbol']} at test line {last['public_line']}"
            if change := transition(events):
                message += " | Observed " + change[:200]
        details[key] = " ".join(message.split())[:560]
    return details


def public_suite(judge, module, source, public, *, host, group="Public"):
    classes = [n for n in ast.parse(public).body if isinstance(n, ast.ClassDef) and n.name == group]
    if len(classes) != 1:
        raise ValueError("Expected one public test class")
    methods = [n.name for n in classes[0].body
               if isinstance(n, ast.FunctionDef) and n.name.startswith("test")]
    if not methods or len(methods) != len(set(methods)) or any(
            not re.fullmatch(r"test_\w+", name) for name in methods):
        raise ValueError("Expected distinct named public tests")
    ids = {name: f"{module}_test.{group}.{name}" for name in methods}
    problems = _evidence(judge, module, source, public, set(ids.values()))

    def check(key):
        def run(self):
            if key in problems:
                self.fail("Public failure " + problems[key])
        return run

    return type(group, (unittest.TestCase,), {
        "__module__": host, **{name: check(key) for name, key in ids.items()},
    })
