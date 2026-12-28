"""Adversarial edits to a copy of the published ledger inputs. Use its original Windows binary."""

import json
import shutil
import tempfile
import unittest
from pathlib import Path
from verify_evidence import ROOT, evidence


class LedgerControls(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = ROOT / "docs/benchmarks/implementation"
        cls.binary = ROOT / "target/release/slopgate.exe"
        evidence(cls.folder, cls.binary)

    def reject(self, name, change, reason):
        with tempfile.TemporaryDirectory() as tmp:
            copy = Path(tmp) / "copy"
            shutil.copytree(self.folder, copy)
            path = copy / (name + ".json")
            report = json.loads(path.read_text())
            change(report)
            path.write_text(json.dumps(report))
            with self.assertRaisesRegex(ValueError, reason):
                evidence(copy, self.binary)

    def test_lost_raw_errors_are_rejected(self):
        self.reject(
            "diagnostics",
            lambda r: r["current"].update(errors=2),
            "inconsistent diagnostic groups",
        )

    def test_false_green_is_rejected(self):
        self.reject(
            "negatives",
            lambda r: r["rejected"].update(crash="PASS"),
            "misleading replay credited",
        )

    def test_branch_change_cannot_be_omitted(self):
        self.reject(
            "events",
            lambda r: r["results"][0]["after_change_ms"].pop(),
            "incomplete event parity",
        )

    def test_compiler_negative_is_required(self):
        self.reject(
            "compilers",
            lambda r: r["exit"].update(strict=0),
            "compiler controls incomplete",
        )

    def test_incomplete_replay_is_rejected(self):
        self.reject(
            "automation", lambda r: r["checks"].pop("java"), "native replay incomplete"
        )

    def test_weakened_grading_cannot_pass(self):
        self.reject(
            "fresh",
            lambda r: r["results"][0]["mutations"].pop(),
            "untuned controls incomplete",
        )

    def test_finished_flag_cannot_cover_a_missing_row(self):
        self.reject("native", lambda r: r["results"].pop(), "partial worker")

    def test_duplicate_profile_cannot_inflate_total(self):
        self.reject(
            "native",
            lambda r: r["results"].__setitem__(1, r["results"][0]),
            "duplicate row",
        )

    def test_other_executable_is_rejected(self):
        self.reject(
            "services", lambda r: r.update(binary_sha256="0" * 64), "binary mismatch"
        )

    def test_missing_group_is_rejected(self):
        self.reject("client", lambda r: r["results"].pop(), "partial cost")

    def test_invalid_cost_is_rejected(self):
        self.reject(
            "client",
            lambda r: r["results"][0].update(tool_response=0),
            "call accounting",
        )

    def test_fictitious_mutation_kill_is_rejected(self):
        self.reject(
            "controls",
            lambda r: r["results"][0]["mutations"].__setitem__(0, "PASS"),
            "control failure",
        )

    def test_fake_hidden_pass_is_rejected(self):
        self.reject(
            "workflow",
            lambda r: r["results"][0]["checks"].update(hidden="FAIL"),
            "control failure",
        )

    def test_mislabeled_profile_is_rejected(self):
        self.reject(
            "profile", lambda r: r.update(repair_profile=False), "incorrect profile"
        )

    def test_discovery_cannot_be_omitted(self):
        self.reject(
            "client",
            lambda r: r["results"][0].update(discovery_response=0),
            "call accounting",
        )

    def test_missing_whole_repetition_is_rejected(self):
        def change(report):
            report["results"] = [r for r in report["results"] if r["iteration"] != 2]
            report["planned"] = len(report["results"])

        self.reject("client", change, "partial cost")

    def test_self_comparison_is_rejected(self):
        self.reject(
            "client",
            lambda r: r.update(previous_sha256=r["binary_sha256"]),
            "comparison baseline",
        )

    def test_missing_rendered_tokens_are_rejected(self):
        self.reject(
            "token-fields",
            lambda r: r["results"][0]["tokens"]["o200k_base"].update(rendered=0),
            "invalid token fields",
        )

    def test_edit_parity_cannot_hide_a_parser_miss(self):
        def change(report):
            row = next(r for r in report["results"] if r["status"] == "PASS")
            row["malformed"]["status"] = "PASS"

        self.reject("source-parity", change, "syntax comparison mismatch")

    def test_dead_before_timeout_cannot_prove_cleanup(self):
        self.reject(
            "tree",
            lambda r: r["results"][0].update(observed_alive=0),
            "process timeout evidence",
        )

    def test_false_speedup_is_rejected(self):
        self.reject(
            "navigation",
            lambda r: r["ranges"]["current"].update(median_ms=0),
            "incorrect navigation timing",
        )

    def test_wrong_automatic_response_is_rejected(self):
        self.reject(
            "automatic",
            lambda r: r["profiles"][0].update(structured=True),
            "automatic client profiles",
        )

    def test_false_acceptance_is_rejected(self):
        def change(report):
            next(row for row in report["results"] if not row["independently_valid"])[
                "accepted"
            ] = True

        self.reject("replay", change, "gate disagrees")

    def test_false_resolution_is_rejected(self):
        self.reject(
            "corpus",
            lambda r: r["tickets"][0].update(resolution="PASS"),
            "cannot grade resolution",
        )

    def test_truncated_cost_samples_are_rejected(self):
        self.reject(
            "latency", lambda r: r["range"].update(runs=1), "insufficient timings"
        )


if __name__ == "__main__":
    unittest.main()
