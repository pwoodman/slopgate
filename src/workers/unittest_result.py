"""Strict unittest recorder, executed with python -I -B -c in the selected copy."""
import json
import os
import sys
import unittest

report = os.environ.pop("SG_CASE_REPORT")
# Build the line set before loading any tests or project modules.
changed = {}
hits = set()
inputs = json.loads(os.environ.pop("SG_COVERAGE_INPUTS", "{}"))
if inputs:
    import difflib
    import dis
    import types

    def executable(code):
        for _, line in dis.findlinestarts(code):
            if line:
                yield line
        for child in code.co_consts:
            if isinstance(child, types.CodeType):
                yield from executable(child)

    for path, digest in inputs.items():
        with open(path, "rb") as stream:
            data = stream.read()
        original = []
        if digest:
            with open(os.path.join(".slopgate", "originals", digest), "rb") as stream:
                original = stream.read().splitlines()
        matcher = difflib.SequenceMatcher(None, original, data.splitlines())
        added = {i + 1 for tag, _, _, a, b in matcher.get_opcodes()
                 if tag in ("insert", "replace") for i in range(a, b)}
        executable_lines = set(executable(compile(data, path, "exec")))
        changed[os.path.normcase(os.path.abspath(path))] = (path, added & executable_lines)

    def trace(frame, event, arg):
        if event == "call":
            filename = os.path.normcase(frame.f_code.co_filename)
            if filename not in changed:
                return None
            path, lines = changed[filename]

            def record(frame, event, arg):
                if event == "line" and frame.f_lineno in lines:
                    hits.add((path, frame.f_lineno))
                return record

            return record
        return None

    sys.settrace(trace)

sys.path.insert(0, os.getcwd())


class Cases(unittest.TextTestResult):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self.collected = []
        self.passed = []
        self.assertions = []

    def startTest(self, test):
        self.collected.append(test.id())
        super().startTest(test)

    def addSuccess(self, test):
        self.passed.append(test.id())
        super().addSuccess(test)

    def addFailure(self, test, err):
        if issubclass(err[0], AssertionError):
            self.assertions.append(test.id())
        super().addFailure(test, err)

    def addSubTest(self, test, subtest, err):
        if err and issubclass(err[0], AssertionError):
            self.assertions.append(test.id())
        super().addSubTest(test, subtest, err)


class Runner(unittest.TextTestRunner):
    resultclass = Cases


program = unittest.main(module=None, argv=["python -m unittest", *sys.argv[1:]], testRunner=Runner, exit=False)
coverage = None
if inputs:
    if sys.gettrace() is not trace:
        raise RuntimeError("Coverage tracing interrupted")
    sys.settrace(None)
    eligible = {(path, n) for path, lines in changed.values() for n in lines}
    coverage = {"eligible": len(eligible), "hit": len(hits),
                "missed": [f"{path}:{n}" for path, n in sorted(eligible - hits)[:6]]}
r = program.result
with open(report, "x", encoding="utf-8") as stream:
    json.dump(dict(changed_lines=coverage, ids=r.collected, passed=r.passed, assertions=r.assertions, failures=len(r.failures),
                   errors=len(r.errors), skipped=len(r.skipped), expected=len(r.expectedFailures),
                   unexpected=len(r.unexpectedSuccesses), version=sys.version.split()[0]), stream)
sys.exit(5 if r.testsRun == 0 else 0 if r.wasSuccessful() else 1)
