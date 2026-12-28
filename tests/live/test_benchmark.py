"""Fast harness invariants, separate from the full MCP control runs."""

from pathlib import Path
import tempfile
import unittest

from bench import (
    CASES,
    COMMAND,
    TEST,
    assess,
    call,
    check,
    fingerprint,
    prepare,
    suite,
    write,
)
from report import compare
from protocol_cost import accepted_receipt, count_payloads


class BenchmarkTests(unittest.TestCase):
    def test_text_receipt_with_and_without_changed_lines(self):
        for coverage in ("", " Changed lines 1/1.", " Changed lines 2/3."):
            text = f'PASS 2 tests.{coverage} Accepted receipt="abc"'
            self.assertEqual(accepted_receipt(text), "abc")

    def test_reject_incomplete_or_invalid_acceptance_text(self):
        for text in (
            'FAIL 2 tests. Accepted receipt="abc"',
            'PASS 0 tests. Accepted receipt="abc"',
            'PASS 2 tests. Changed lines 3/1. Accepted receipt="abc"',
            'PASS 2 tests. Changed lines 1/1.',
            'PASS 2 tests. Accepted receipt="abc"\nFAIL',
        ):
            with self.subTest(text=text), self.assertRaises(ValueError):
                accepted_receipt(text)

    def test_token_fields_are_separate_and_wrappers_are_excluded(self):
        class Recorder:
            def __init__(self):
                self.values = []

            def encode_ordinary(self, text):
                self.values.append(text)
                return text

        payloads = [
            ({}, {"tools": [{"name": "x"}]}),
            (
                {"n": 1},
                {
                    "content": [{"text": "red"}, {"text": "green"}],
                    "structuredContent": {"n": 2},
                    "ignored": "not a tool result",
                },
            ),
            ({}, {"content": [{"text": "ok"}]}),
        ]
        recorder = Recorder()
        counts = count_payloads(payloads, recorder)
        self.assertEqual(
            recorder.values,
            ['[{"name":"x"}]', '{"n":1}', "{}", "red", "green", "ok", '{"n":2}'],
        )
        self.assertEqual(
            counts, dict(definitions=14, arguments=9, rendered=10, structured=7)
        )

    def test_scope_includes_dirty_work_and_new_files(self):
        case = CASES["pagination"]
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            prepare(root, case)
            before = fingerprint(root)
            write(root, "orders.py", case.source.replace(case.bug, case.fix))
            write(root, TEST, suite(case.regression))
            readme = (root / "README.md").read_bytes()
            write(root, "README.md", "Service maintenance\n")
            self.assertFalse(assess(root, case, before)["scope_pass"])
            (root / "README.md").write_bytes(readme)
            write(root, "helper.py", "pass\n")
            self.assertFalse(assess(root, case, before)["scope_pass"])

    def test_import_errors_and_skips_cannot_count_as_detected_defects(self):
        case = CASES["pagination"]
        self.assertEqual(
            check(case, case.source, suite("import made_up_sg_test_module")), "ERROR"
        )
        self.assertEqual(
            check(case, case.source, suite("self.skipTest('pending')")),
            "EMPTY_OR_SKIPPED",
        )
        self.assertEqual(
            check(
                case,
                case.source,
                suite("print('Ran 10 tests. OK'); self.fail('wrong result')"),
            ),
            "FAIL",
        )
        self.assertEqual(
            check(case, case.source, suite("self.fail('detected')")), "FAIL"
        )

    def test_passing_duplicate_tests_do_not_authorize_silently_dropped_writes(self):
        case = CASES["webhooks"]
        # The same incomplete suite passes both versions. The gate must distinguish them.
        regression = suite("""import sqlite3
from inbox import setup, receive
db = sqlite3.connect(':memory:')
setup(db)
self.assertTrue(receive(db, 'a', 'e', 'first'))
self.assertFalse(receive(db, 'a', 'e', 'second'))
""")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            prepare(root, case)
            call(
                root,
                "begin_task",
                title="Handle duplicates",
                requirements=["deduplicate"],
                acceptance=["tests pass"],
                scope=["inbox.py", TEST],
            )
            write(root, TEST, regression)
            for variant, expected in [(case.mutants[0], "FAIL"), (case.fix, "PASS")]:
                with self.subTest(sql=variant):
                    write(root, "inbox.py", case.source.replace(case.bug, variant))
                    result = call(root, "run_smart", argv=COMMAND.split(), verify=True)
                    self.assertEqual(result["command_status"], "PASS")
                    self.assertEqual(result["test_passed"], 2)
                    self.assertEqual(result["status"], expected)
                    if expected == "FAIL":
                        slugs = [f["slug"] for f in result["verification"]["findings"]]
                        self.assertIn("broad_sqlite_conflict", slugs)
                        with self.assertRaisesRegex(RuntimeError, "not_accepted"):
                            call(root, "finish_task")
                    else:
                        self.assertEqual(call(root, "finish_task")["status"], "PASS")

    def test_matched_three_way_and_total_failed_cost(self):
        record = dict(
            case="a",
            trial=1,
            model="local",
            status="PASS",
            scope_pass=True,
            elapsed_s=10,
            model_steps=1,
            tools=[["inspect", "completed"]],
            tool_output_bytes=200,
            tokens={"input": 50},
        )
        rows = [dict(record, arm=arm) for arm in ("plain", "mcp", "previous")]
        rows.append(
            dict(record, arm="mcp", elapsed_s=300, trial=2, status="UNVERIFIED")
        )
        report = dict(
            planned_arms=["plain", "mcp", "previous"],
            planned_cases=["a", "b"],
            results=rows,
            repeat=2,
        )
        result = compare(report)
        self.assertEqual(result["complete_pairs"], 1)
        self.assertEqual(len(result["excluded"]), 3)
        self.assertEqual(
            result["intention_to_run"]["mcp"]["cost_per_strict_success"]["seconds"], 310
        )
        self.assertEqual(
            result["intention_to_run"]["mcp"]["elapsed_all_attempts_s"], 310
        )
        self.assertEqual(result["intention_to_run"]["previous"]["missing"], 3)
        self.assertIsNone(
            result["paired"]["mcp_minus_plain"]["seconds"]["cluster_ci95"]
        )
        rows[0]["model"] = "different"
        with self.assertRaises(ValueError):
            compare(report)

    def test_untuned_arms_reject_prompt_drift(self):
        run = dict(case="a", trial=1, status="PASS", model="local", automatic=True)
        rows = [dict(run, arm=arm, prompt_sha256=arm) for arm in ("plain", "mcp")]
        with self.assertRaisesRegex(ValueError, "untuned prompts"):
            compare(dict(results=rows, automatic=True))
        rows[0].pop("prompt_sha256")
        rows[1].pop("prompt_sha256")
        with self.assertRaisesRegex(ValueError, "untuned prompts"):
            compare(dict(results=rows, automatic=True))

    def test_unpaired_or_unverified_runs_are_excluded(self):
        rows = [{"case": "billing", "arm": "mcp", "trial": 1, "status": "PASS"}]
        self.assertEqual(compare({"results": rows})["complete_pairs"], 0)
        rows.append(dict(rows[0], arm="plain", status="UNVERIFIED"))
        comparison = compare({"results": rows})
        self.assertEqual(comparison["totals"], {})
        self.assertIsNone(
            comparison["intention_to_run"]["mcp"]["elapsed_all_attempts_s"]
        )
        self.assertEqual(len(comparison["excluded"]), 1)
        with self.assertRaises(ValueError):
            compare({"results": rows + [rows[0]]})


if __name__ == "__main__":
    unittest.main()
