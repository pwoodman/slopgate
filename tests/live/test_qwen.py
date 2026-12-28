"""Tamper checks on copies of the local Qwen run. No model access."""

import copy
import json
import unittest

import humaneval_pilot as he
from audit_qwen import PUBLISHED, validate
from qwen_results import paired_costs


class ReportTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.plan = json.loads((PUBLISHED / "control.json").read_bytes())["plan"]
        cls.data = json.loads((PUBLISHED / "qwen-optional.json").read_bytes())
        validate(cls.data, cls.plan, False)

    def reject(self, mutate):
        data = copy.deepcopy(self.data)
        mutate(data)
        with self.assertRaises(ValueError):
            validate(data, self.plan, False)

    def test_missing_attempt(self):
        self.reject(lambda d: d["rows"].pop())

    def test_shuffled_attempts(self):
        self.reject(lambda d: d["rows"].reverse())

    def test_mixed_prompts(self):
        self.reject(lambda d: d["rows"][0].update(prompt_sha256="a" * 64))

    def test_fake_usage(self):
        self.reject(lambda d: d["rows"][0].update(used_mcp=True))

    def test_fabricated_timeout_success(self):
        self.reject(
            lambda d: next(r for r in d["rows"] if r["problem"] == "timeout").update(
                passed=True
            )
        )

    def test_lowered_token_total(self):
        self.reject(lambda d: d["summary"]["arms"]["mcp"].update(input=1))

    def test_masked_error(self):
        self.reject(
            lambda d: next(r for r in d["rows"] if r["problem"] == "timeout")[
                "tools"
            ].pop()
        )

    def test_direct_tool_exposure(self):
        data = json.loads((PUBLISHED / "qwen-direct.json").read_bytes())
        validate(data, self.plan, True)
        data["exposed"].append("verify_slop")
        with self.assertRaisesRegex(ValueError, "wrong tool exposure"):
            validate(data, self.plan, True)

    def test_costs_include_timeouts_and_missing_counters(self):
        def sample(seconds):
            return {"elapsed_s": seconds, "model_steps": 3, "tokens": {"input": 100}}

        plain = {"a": sample(10), "b": sample(10)}
        mcp = {"b": sample(120), "a": sample(5)}
        mcp["b"].update(problem="timeout", tokens=None)
        costs = paired_costs(plain, mcp)
        self.assertEqual(costs["seconds_pct"], -525.0)
        self.assertEqual(costs["faster"], 1)
        self.assertIsNone(costs["input_pct"])
        self.assertIsNone(costs["output_pct"])
        with self.assertRaises(ValueError):
            paired_costs(plain, {"b": sample(10)})

    def test_prompt_helpers_are_independent_of_candidate(self):
        row = {
            "prompt": "def double(x): return 2*x\ndef half(x): pass\n",
            "entry_point": "half",
            "test": "def check(f):\n    assert f(double(4)) == 4",
        }
        grade = he.grader(prompt_helpers=True)
        self.assertTrue(grade(row, "def half(x): return x//2"))
        self.assertFalse(grade(row, "def double(x): return x\ndef half(x): return x"))
        self.assertFalse(grade(row, row["prompt"]))

    def test_wrong_arm(self):
        self.reject(lambda d: d.update(mcp_only=True))


if __name__ == "__main__":
    unittest.main()
