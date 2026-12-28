"""The host must never infer a successful test from a partial guest run."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent / "live" / "paired"))
from public_bridge import public_suite

PUBLIC = """class Public:
    def test_add(self):
        self.assertEqual(s.add(1), 1)
    def test_zero(self):
        self.assertEqual(s.value(), 0)
"""
FAIL = "account_test.Public.test_add"
PASS = "account_test.Public.test_zero"


def result(ids, wrong="0 != 1"):
    log = "".join(f"{key.split('.')[-1]} ({key}) ... {'FAIL' if key == FAIL else 'ok'}\n"
                  for key in ids)
    failed = FAIL in ids
    if failed:
        log += f"==========\nFAIL: test_add ({FAIL})\n----------\nAssertionError: {wrong}\n"
    log += "----------\n" + ("FAILED (failures=1)" if failed else "OK")
    return dict(log=log, exit=int(failed), count=len(ids), green=not failed,
                trace={FAIL: [dict(event="call", symbol="Account.add", line=2, public_line=3)]})


class Runner:
    def __init__(self, *responses):
        self.responses = iter(responses)
        self.requests = []

    def test(self, module, source, tests, **options):
        self.requests.append(options.get("trace_cases"))
        return next(self.responses)


def load(runner):
    return public_suite(runner, "account", "not valid Python", PUBLIC, host="host")


class BridgeTests(unittest.TestCase):
    def test_failure_id_and_matching_replay(self):
        runner = Runner(result([FAIL, PASS]), result([FAIL]))
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(load(runner))
        report = unittest.TestResult()
        suite.run(report)
        self.assertEqual(runner.requests, [None, (FAIL,)])
        self.assertEqual(report.testsRun, 2)
        self.assertEqual(len(report.failures), 1)
        case, trace = report.failures[0]
        self.assertEqual(case.id(), "host.Public.test_add")
        self.assertIn("Call Account.add at test line 3", trace)

    def test_trace_must_reproduce_the_failure(self):
        suite = load(Runner(result([FAIL, PASS]), result([FAIL], "2 != 1")))
        with self.assertRaises(AssertionError) as err:
            suite().test_add()
        self.assertIn("expected 1, actual 0", str(err.exception))
        self.assertNotIn("Call Account", str(err.exception))

    def test_missing_duplicate_and_substituted_results_are_inconclusive(self):
        for ids in ([PASS], [PASS, PASS], [PASS, "account_test.Public.test_unknown"]):
            with self.subTest(ids=ids), self.assertRaises(RuntimeError):
                load(Runner(result(ids)))


if __name__ == "__main__":
    unittest.main()
