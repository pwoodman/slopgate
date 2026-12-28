"""Evidence integrity tests. Never execute model-generated code here."""

import copy
import json
import unittest

import audit_repairs as audit
import repair_benchmark as study
import repair_results


class StudyTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = json.loads((audit.FOLDER / "paired.json").read_bytes())
        audit.audit(cls.data)

    def reject(self, mutate):
        altered = copy.deepcopy(self.data)
        mutate(altered)
        with self.assertRaises(ValueError):
            audit.audit(altered)

    def test_dropped_attempt(self):
        self.reject(lambda d: d["rows"].pop())

    def test_prompt_drift(self):
        self.reject(lambda d: d["rows"][0].update(prompt_sha256="f" * 64))

    def test_crossover(self):
        def change(d):
            row = d["rows"][0]
            row["tools"][0] = ["read", "completed"]
            row["measurements"][0].update(tool="read", status="completed")

        self.reject(change)

    def test_inflated_mutations(self):
        self.reject(lambda d: d["rows"][0]["grade"].update(killed=100))

    def test_inflated_strict_pass(self):
        def change(d):
            g = d["rows"][0]["grade"]
            g["checks"]["original"] = "ERROR"
            g["strict"] = True

        self.reject(change)

    def test_timeout_costs_retained(self):
        row = copy.deepcopy(self.data["rows"][0])
        row.update(problem="timeout", elapsed_s=150, tokens=None)
        stats = study.summarize([row])[row["arm"]]
        self.assertEqual(stats["client_s"], 150)
        self.assertEqual(stats["strict"], 0)
        self.assertIsNone(stats["tokens"]["input"])
        self.assertIsNone(stats["uncached_io_per_strict"])

    def test_invalid_suite_cannot_earn_fault_credit(self):
        row = copy.deepcopy(self.data["rows"][0])
        for key, bad in (
            ("reference", "FAIL"),
            ("candidate", "ERROR"),
            ("original", "PASS"),
        ):
            with self.subTest(key=key):
                trial = copy.deepcopy(row)
                trial["grade"]["checks"][key] = bad
                self.assertEqual(repair_results.valid_detections(trial), 0)

    def test_sensitivity_report(self):
        self.assertEqual(
            repair_results.results(self.data),
            json.loads((audit.FOLDER / "sensitivity.json").read_bytes()),
        )

    def test_negative_bytes(self):
        self.reject(lambda d: d["rows"][0]["measurements"][0].update(error_bytes=-1))

    def test_unknown_test_status(self):
        self.reject(lambda d: d["rows"][0]["grade"]["checks"].update(hidden="GREEN"))

    def test_wrong_counts(self):
        self.reject(lambda d: d["summary"]["mcp"].update(steps=0))

    def test_empty_assertion_is_weak(self):
        c = study.HARD["inventory"]
        fixed = c.source.replace(c.bug, c.fix)
        g = study.score(
            c,
            fixed,
            study.bench.suite("self.assertTrue(True)"),
            sorted([c.module + ".py", study.bench.TEST]),
        )
        self.assertTrue(g["functional"])
        self.assertFalse(g["strict"])


if __name__ == "__main__":
    unittest.main()
