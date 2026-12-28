"""State, order and coordinated repair checks against the packaged MCP."""
import argparse
import json
import sys
import tempfile
import unittest
from pathlib import Path

from automation import session, write

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "install"))
from behavior_cases import (check_sequence, interaction_sequences, interaction_suite,
                            operation_sequences, raised, returned)

BINARY = ROOT / "target/release/slopgate.exe"
ARGV = "python -m unittest discover -s tests".split()


class InteractionTests(unittest.TestCase):
    def test_all_pairs_repeats_and_recovery_after_each_setup(self):
        cases = interaction_sequences((1, 2), prefixes=((), (0,)), recovery=("undo",))
        self.assertEqual(cases, ((1, 1, "undo"), (1, 2, "undo"), (2, 1, "undo"), (2, 2, "undo"),
                                 (0, 1, 1, "undo"), (0, 1, 2, "undo"),
                                 (0, 2, 1, "undo"), (0, 2, 2, "undo")))
        for options in (dict(alphabet=[]), dict(alphabet=range(9)),
                        dict(alphabet=[1], prefixes=[range(9)]),
                        dict(alphabet=[1], recovery=range(5)),
                        dict(alphabet=range(8), prefixes=[()] * 5)):
            with self.assertRaises(ValueError):
                interaction_sequences(**options)

    def test_recovery_after_rejection_has_separate_reproducible_ids(self):
        def transition(state, n):
            if n < 0:
                return state, raised(ValueError, n)
            return state + [n], returned(None)

        def apply(subject, n):
            if n < 0:
                subject.rejected = True
                raise ValueError(n)
            if not subject.rejected:
                subject.append(n)

        class Queue(list):
            rejected = False

        suite = interaction_suite(host="example", make=Queue, initial=[], model=lambda: transition,
                                  apply=apply, observe=list, alphabet=[1, -1], recovery=[2])
        for _ in range(2):
            report = unittest.TestResult()
            unittest.defaultTestLoader.loadTestsFromTestCase(suite).run(report)
            self.assertEqual(report.testsRun, 4)
            self.assertFalse(report.errors)
            self.assertEqual([case.id() for case, _ in report.failures],
                             [f"example.Interactions.test_path_{i:03d}" for i in (1, 2, 3)])
            self.assertIn("state after [1, -1, 2]", report.failures[0][1])


class RepairBehavior(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.files = {
            "api.py": (
                "class Line:\n"
                "    def __init__(self):\n        self.items = []\n"
                "    def push(self, x):\n        self.items.insert(0, x)\n"
                "    def pull(self):\n        return self.items.pop(0)\n"
                "    def view(self):\n        return tuple(self.items)\n"
                "    def unrelated(self):\n        return self.items_total\n"
                "class Other:\n    def touch(self):\n        self.items.clear()\n"
            ).replace("\n", "\r\n"),
            "tests/test_line.py": (
                "import unittest\nfrom api import Line\n"
                "class Check(unittest.TestCase):\n"
                "    def test_order(self):\n        q = Line()\n        q.push(3)\n"
                "        q.push(1)\n        self.assertEqual(q.view(), (3, 1))\n"
                "    def test_empty(self):\n        self.assertEqual(Line().view(), ())\n"
            ),
        }
        write(self.root, self.files)

    def test_unseen_observer_and_atomic_bundle(self):
        with session(BINARY, self.root, timeout=90) as (call, _, __):
            call("begin_task", title="Keep arrival order", scope=list(self.files))
            failure = call("run_smart", argv=ARGV, full=True)
            report = call("probe", kind="repair", target="api.py", caller="tests/test_line.py",
                          sample=failure["stderr_preview"], detail="minimal")
            plan = report["behavior"]
            self.assertFalse(report["gate_evidence"])
            self.assertEqual(len(plan["shared_state"]), 1)
            edge = plan["shared_state"][0]
            self.assertEqual(edge["field"], "self.items")
            self.assertEqual(set(edge["writers"]), {"Line.push", "Line.pull"})
            self.assertEqual(edge["observers"], ["Line.view"])
            self.assertNotIn("Other.", json.dumps(plan))
            self.assertTrue(any("tie policy" in q for q in plan["checks"]))
            base = dict(path="api.py", expected_hash=report["expected_hash"])
            same = dict(base, symbol="Line.view", replace="def view(self):\n    return tuple(self.items)")
            edit = dict(base, symbol="Line.push", replace="def push(self, x):\n    self.items.append(x)")
            call("patch_exact", fail=True, **same)
            call("patch_exact", fail=True, **same, also=[same, edit])
            call("patch_exact", fail=True, **edit, also=[dict(same, expected_hash="0" * 64)])
            self.assertEqual((self.root/"api.py").read_bytes(), self.files["api.py"].encode())
            result = call("patch_exact", **same, also=[edit], run=ARGV, evaluate=True)
            self.assertEqual(result["unchanged_symbols"], ["api.py:Line.view"])
            self.assertTrue(result["evaluation"]["reproduced"])
            checks = result["evaluation"]["contract_checks"]
            self.assertEqual({c["kind"] for c in checks}, {"order", "state_transition"})
            self.assertTrue(all(c["outcome"] == "detected" and c["tests"] for c in checks), checks)
            self.assertTrue(any(row["kind"] == "ordering" for row in result["regression_risks"]))
            expected = self.files["api.py"].replace("insert(0, x)", "append(x)")
            self.assertEqual((self.root/"api.py").read_bytes(), expected.encode())

    def test_contract_budget_reaches_other_file(self):
        write(self.root, {"helpers.py": "def ordered(values):\n    return values\n",
                          "tests/test_line.py": self.files["tests/test_line.py"] +
                          "    def test_sorted(self):\n        from helpers import ordered\n"
                          "        self.assertEqual(ordered([3, 1]), [1, 3])\n"})
        with session(BINARY, self.root, timeout=90) as (call, _, __):
            call("begin_task", title="Preserve both orders", scope=[*self.files, "helpers.py"])
            def change(path, symbol, replace):
                return dict(path=path, symbol=symbol, replace=replace,
                            expected_hash=call("inspect", path=path)["expected_hash"])
            first = change("api.py", "Line.push", "def push(self, x):\n    self.items.append(x)")
            second = change("helpers.py", "ordered", "def ordered(values):\n    return sorted(values)")
            result = call("patch_exact", **first, also=[second], run=ARGV, evaluate=True)
            checks = result["evaluation"]["contract_checks"]
            # The sorted return has two independent probes (order and return).
            self.assertEqual([c["path"] for c in checks],
                             ["api.py", "helpers.py", "api.py", "helpers.py"])
            self.assertEqual({c["kind"] for c in checks if c["path"] == "helpers.py"},
                             {"order", "return"})
            self.assertTrue(all(c["outcome"] == "detected" for c in checks), checks)

    def test_state_model_prevents_net_gain_with_a_regression(self):
        tests = self.files["tests/test_line.py"] + """
    def test_more_arrivals(self):
        q = Line()
        q.push(1)
        q.push(4)
        q.push(3)
        self.assertEqual(q.view(), (1, 4, 3))

    def test_existing_orders(self):
        from behavior_cases import check_sequence, returned
        def make():
            q = Line()
            q.items = [11, 7, 13]
            return q
        def transition(state, _):
            return state[1:], returned(state[0])
        check_sequence(self, make, (11, 7, 13), transition, lambda q, _: q.pull(),
                       lambda q: q.view(), ("pull", "pull"))
"""
        write(self.root, {"tests/test_line.py": tests, "behavior_cases.py":
                          (ROOT/"install/behavior_cases.py").read_text(encoding="utf8")})
        with session(BINARY, self.root, timeout=90) as (call, _, __):
            call("begin_task", title="Preserve existing orders", scope=[*self.files, "behavior_cases.py"])
            base = dict(path="api.py", expected_hash=call("inspect", path="api.py")["expected_hash"])
            fix = dict(base, symbol="Line.push", replace="def push(self, x):\n    self.items.append(x)")
            regression = dict(base, symbol="Line.pull", replace="def pull(self):\n    return self.items.pop()")
            rejected = call("patch_exact", **fix, also=[regression], evaluate=True, run=ARGV)
            self.assertEqual(rejected["status"], "REJECTED")
            evaluation = rejected["evaluation"]
            self.assertEqual(evaluation["baseline_failures"], 2)
            self.assertEqual(evaluation["candidate_failures"], 1)
            self.assertTrue(evaluation["regressed"][0].endswith("test_existing_orders"))
            self.assertEqual((self.root/"api.py").read_bytes(), self.files["api.py"].encode())
            accepted = call("patch_exact", **fix, evaluate=True, run=ARGV)
            self.assertEqual(accepted["evaluation"]["candidate_failures"], 0)
            self.assertTrue(accepted["evaluation"]["reproduced"])

    def test_single_item_example_does_not_establish_order(self):
        write(self.root, {"tests/test_line.py": self.files["tests/test_line.py"]
                          .replace("        q.push(1)\n", "")
                          .replace("(3, 1)", "(3,)"),
                          "api.py": self.files["api.py"].replace("self.items.insert(0, x)", "self.items.clear()")})
        with session(BINARY, self.root, timeout=90) as (call, _, __):
            call("begin_task", title="Check single item", scope=list(self.files))
            result = call("patch_exact", path="api.py", symbol="Line.push", evaluate=True, run=ARGV,
                          expected_hash=call("inspect", path="api.py")["expected_hash"],
                          replace="def push(self, x):\n    self.items.append(x)")
            report = result["evaluation"]
            self.assertEqual({c["kind"]: c["outcome"] for c in report["contract_checks"]},
                             {"state_transition": "detected", "order": "survived"})
            self.assertFalse(report["gate_evidence"])

    def test_rejection_must_preserve_state(self):
        def transition(state, value):
            if value < 0:
                return state, raised(ValueError, value)
            return state + [value], returned(None)

        def push(state, value):
            state.append(value)
            if value < 0:
                raise ValueError(value)

        with self.assertRaisesRegex(AssertionError, r"state after \[4, -1\]"):
            check_sequence(self, list, [], transition, push, list, [4, -1, 3])

    def test_seeded_histories_are_reproducible(self):
        a = operation_sequences(("push", "pull", "reset"), seed=4)
        self.assertEqual(a, operation_sequences(("push", "pull", "reset"), seed=4))
        self.assertNotEqual(a, operation_sequences(("push", "pull", "reset"), seed=5))
        self.assertEqual(a[1][:-1], a[0][::-1])
        self.assertEqual(a[2][0], a[2][2])
        self.assertEqual(a[2][-1], a[2][-2])
        with self.assertRaises(ValueError):
            operation_sequences([], seed=4)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=BINARY)
    BINARY = parser.parse_args().binary.resolve(strict=True)
    unittest.main(argv=[__file__], verbosity=2)
