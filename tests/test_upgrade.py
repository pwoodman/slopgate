"""Regression checks through a real, isolated stdio server."""
import argparse
import hashlib
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from automation import session, write

BINARY = Path(__file__).resolve().parents[1] / "target/release/slopgate.exe"
ARGV = "python -m unittest discover -s tests".split()


class Upgrade(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.files = {
            "api.py": "from helpers import clean\r\n\r\ndef label(n, name):\r\n    return None\r\n",
            "helpers.py": "def clean(name):\n    return name\n",
            "tests/test_api.py": (
                "import unittest\nfrom api import label\nclass Public(unittest.TestCase):\n"
                "    def test_valid(self):\n        self.assertEqual(label(3, ' X '), 'X')\n"
                "    def test_boundary(self):\n        self.assertEqual(label(0, 'Z'), 'Z')\n"
                "    def test_negative(self):\n        with self.assertRaises(ValueError) as cm:\n"
                "            label(-1, 'X')\n        self.assertEqual(cm.exception.args, (-1,))\n"
            ),
        }
        write(self.root, self.files)

    def test_coordinated_contracts_and_metrics(self):
        with session(BINARY, self.root, metrics=True, timeout=90) as (call, _, __):
            call("begin_task", title="private_marker", scope=list(self.files))
            failed = call("run_smart", argv=ARGV, full=True)
            self.assertEqual(failed["outcome"], "assertion_failure")
            request = dict(kind="repair", target="api.py", caller="tests/test_api.py",
                           sample=failed["stderr_preview"], also=["helpers.py"])
            reports = [call("probe", **request, detail=d) for d in ("minimal", "focused", "expanded")]
            small, focused, large = reports
            self.assertLess(len(json.dumps(small)), len(json.dumps(focused)))
            self.assertEqual(large["expected_hash"], small["expected_hash"])
            self.assertTrue(any("label" in link for link in focused["call_sites"]), focused["call_sites"])
            version = small["related_versions"][0]
            self.assertEqual(version["expected_hash"], hashlib.sha256(self.files["helpers.py"].encode()).hexdigest())
            for bad in [["../secret.py"], ["api.py"], ["helpers.py"] * 4]:
                call("probe", **dict(request, also=bad), fail=True)
            call("probe", **request, detail="private_marker", fail=True)
            changed = "def label(n, name):\n    if n < 0:\n        raise ValueError(n)\n    return clean(name)"
            other = dict(version, symbol="clean", replace="def clean(name):\n    return name.strip()")
            result = call("patch_exact", path="api.py", expected_hash=small["expected_hash"], symbol="label",
                          replace=changed, also=[other], run=ARGV, evaluate=True, verify=True)
            evaluation = result["evaluation"]
            self.assertTrue(evaluation["retained"] and evaluation["reproduced"])
            self.assertFalse(evaluation["gate_evidence"])
            self.assertEqual(evaluation["remaining"], [])
            checks = evaluation["contract_checks"]
            expected = {
                ("api.py", "guard"): "inconclusive",
                ("api.py", "boundary"): "inconclusive",
                ("api.py", "exception_payload"): "detected",
                ("api.py", "return"): "detected",
                ("helpers.py", "normalization"): "detected",
                ("helpers.py", "return"): "detected",
            }
            self.assertCountEqual([(c["path"], c["kind"]) for c in checks], expected.keys())
            for check in checks:
                outcome = expected[check["path"], check["kind"]]
                self.assertEqual(check["outcome"], outcome)
                self.assertTrue(check["tests"])
                if outcome == "inconclusive":
                    self.assertEqual(check["reason"], "test_error")
                    self.assertTrue(any(t.endswith("test_boundary") for t in check["tests"]))
                else:
                    self.assertEqual(check["reason"], "assertion_failure")
            self.assertIn(changed.replace("\n", "\r\n").encode(), (self.root/"api.py").read_bytes())
            self.assertEqual((self.root/"helpers.py").read_text(), other["replace"] + "\n")
            self.assertEqual(result["run"]["outcome"], "tests_passed")
        log, = (self.root/".slopgate").glob("metrics-*.jsonl")
        raw = log.read_text()
        for private in ("api.py", "helpers.py", "private_marker", "ValueError", "unittest", "secret.py"):
            self.assertNotIn(private, raw)
        rows = list(map(json.loads, raw.splitlines()))
        self.assertEqual(rows[-1]["checks"], len(expected))
        self.assertEqual(rows[-1]["survived"], 0)
        self.assertEqual(rows[-1]["inconclusive"], 2)
        self.assertEqual(rows[-1]["sequence"], len(rows))
        self.assertTrue(all(r["request_bytes"] and r["response_bytes"] for r in rows))
        with log.open("ab") as stream:
            stream.write(b'{"truncated"')
        report = json.loads(subprocess.check_output(
            [sys.executable, Path(__file__).resolve().parents[1]/"install/metrics.py", self.root]))
        self.assertEqual(report["malformed_rows"], 1)
        self.assertEqual(sum(group["calls"] for group in report["groups"]), len(rows))
        later = {r["reason"]: r["later_test_passes_in_task"] for r in report["recurring_problems"]}
        self.assertEqual(later["assertion"], 1)
        self.assertEqual(later.get("gate_fail", 0), 0)
        self.assertEqual(sum(group.get("passing_test_runs", 0) for group in report["groups"]), 1)

    def test_surviving_contract_is_not_verification(self):
        write(self.root, {"tests/test_api.py": "import unittest\nfrom api import label\n"
                          "class Public(unittest.TestCase):\n"
                          "    def test_valid(self):\n        self.assertEqual(label(3, 'X'), 'X')\n"})
        with session(BINARY, self.root, timeout=90) as (call, _, __):
            call("begin_task", title="repair", scope=list(self.files))
            version = call("inspect", path="api.py")["expected_hash"]
            result = call("patch_exact", path="api.py", symbol="label", expected_hash=version,
                          replace="def label(n, name):\n    return name if n >= 0 else None",
                          evaluate=True, run=ARGV)
            evaluation = result["evaluation"]
            self.assertCountEqual(
                [(c["kind"], c["outcome"]) for c in evaluation["contract_checks"]],
                [("return", "detected"), ("boundary", "survived")],
            )
            self.assertFalse(evaluation["gate_evidence"])
            self.assertIn("contract gaps", evaluation["next"])
        self.assertFalse(list((self.root/".slopgate").glob("metrics-*.jsonl")))

    def test_link_and_stop_on_unchanged_failure(self):
        write(self.root, {"api.py": "from helpers import clean\ndef label(n, name):\n    return clean(name)\n"})
        with session(BINARY, self.root, timeout=90) as (call, _, __):
            call("begin_task", title="repair", scope=list(self.files))
            rows = [call("run_smart", argv=ARGV, full=True) for _ in range(3)]
            self.assertIn("api.py", rows[0]["repair_hint"])
            self.assertIn("helpers.py", rows[1]["repair_hint"])
            self.assertFalse(rows[1]["recovery"]["retry_unchanged"])
            self.assertNotIn("repair_hint", rows[2])
            self.assertIn("Stop", rows[2]["recovery"]["next"])

    def test_duplicate_bundle_has_one_retry_and_no_writes(self):
        with session(BINARY, self.root, timeout=90) as (call, _, __):
            call("begin_task", title="repair", scope=list(self.files))
            edit = dict(path="helpers.py", symbol="clean", replace="def clean(name):\n    return name.strip()",
                        expected_hash=call("inspect", path="helpers.py")["expected_hash"])
            for retryable in (True, False):
                rejected = call("patch_exact", **edit, also=[edit], fail=True)
                self.assertEqual(rejected["code"], "invalid_response")
                self.assertEqual(rejected["retryable"], retryable)
                self.assertEqual((self.root/"helpers.py").read_text(), self.files["helpers.py"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=BINARY)
    BINARY = parser.parse_args().binary.resolve(strict=True)
    unittest.main(argv=[__file__], verbosity=2)
