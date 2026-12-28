"""No submitted code is executed by these report tampering tests."""

import copy
import json
import unittest

import bench
import quality_trial as trial


class AuditTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = json.loads(
            (bench.ROOT / "docs/benchmarks/quality/quality.json").read_bytes()
        )
        trial.audit(cls.data)

    def reject(self, change):
        data = copy.deepcopy(self.data)
        change(data)
        with self.assertRaises(ValueError):
            trial.audit(data)

    def test_prompt_changed(self):
        self.reject(lambda d: d["rows"][0].update(prompt_sha256="0" * 64))

    def test_trial_shortened(self):
        self.reject(lambda d: d["rows"].pop())

    def test_failed_assertion_replaced_by_exception(self):
        def change(data):
            g = data["rows"][0]["grade"]
            g["checks"]["original"] = "ERROR"
            g["strict"] = True

        self.reject(change)

    def test_receipt_required_for_all_marks(self):
        row = copy.deepcopy(self.data["rows"][0])
        row.update(accepted=False, problem=None, exit=0)
        row["grade"]["strict"] = True
        self.assertEqual(trial.summarize([row])["strict_accepted"], 0)

    def test_timeout_never_counts_as_success(self):
        row = copy.deepcopy(self.data["rows"][0])
        row.update(accepted=True, problem="timeout", elapsed_s=150)
        row["grade"]["strict"] = True
        self.assertEqual(trial.summarize([row])["strict_accepted"], 0)

    def test_fault_count(self):
        self.reject(lambda d: d["rows"][0]["grade"].update(killed=999))

    def test_inputs_changed(self):
        self.reject(lambda d: d["inputs"].clear())


if __name__ == "__main__":
    unittest.main()
