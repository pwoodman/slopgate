"""Offline controls for the OpenCode/NIM holdout adapter."""
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

try:
    import nvidia_scoped_holdout as trial
except (ImportError, FileNotFoundError):
    trial = None


@unittest.skipUnless(trial and (trial.BASE / "wasi.toml").is_file(),
                     "requires the prepared WASI fixtures")
class HoldoutAdapterTests(unittest.TestCase):
    def test_resume_keeps_scored_failure_and_rejects_wrong_build(self):
        case = trial.EXERCISES[0]
        manifest = {"model": trial.MODEL, "settings": trial.TEMPLATE, "binary_sha256": "build",
                    "plugin_sha256": "plugin", "planned_pairs": len(trial.EXERCISES)}
        failed = {"name": case.name, "arm": "native", "status": "FAIL", "connected": False,
                  "cost": 0, "stable": True}
        lost = {**failed, "arm": "mcp", "status": "INCOMPLETE", "connected": True}
        with tempfile.TemporaryDirectory() as tmp:
            previous = Path(tmp) / "prior"
            output = Path(tmp) / "next"
            output.mkdir()
            path = previous / (case.name + "-native")
            path.mkdir(parents=True)
            files = {"limits.py": case.source, "check_api.py": trial.adapted(case.public, case.name),
                     "API.md": case.spec + "\n"}
            (path / "input.json").write_text(json.dumps({"files": files}))
            for filename in ("events.jsonl", "result.txt", "stderr.log"):
                (path / filename).write_text("preserved")
            (previous / "results.json").write_text(json.dumps(
                {**manifest, "results": [failed, lost], "complete": False}))
            with self.assertRaises(ValueError):
                trial.carry_forward(previous, output, {**manifest, "binary_sha256": "changed"})
            retained = trial.carry_forward(previous, output, manifest)
            self.assertEqual(retained, {(case.name, "native"): failed})
            self.assertEqual(manifest["resume"]["interrupted"], [lost])
            self.assertEqual((output / path.name / "result.txt").read_text(), "preserved")
            self.assertFalse((output / (case.name + "-mcp")).exists())

    def test_both_arms_grade_a_reference_and_expose_only_public_fixtures(self):
        case = trial.EXERCISES[0]
        judge = trial.CachedJudge()
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            def run(_args, *, env, cwd, stdout, stderr, timeout):
                self.assertEqual(timeout, 90)
                Path(cwd, "limits.py").write_text(case.reference, encoding="utf-8")
                stdout.write((json.dumps({"type": "step_finish", "part":
                              {"tokens": {"output": 1}, "cost": 0}}) + "\n").encode())
                if "SLOPGATE_SCOPED_TASK" in env:
                    stderr.write(b'mcp connected" server=slopgate tools=10\n')
                return SimpleNamespace(returncode=0)
            with patch.object(trial.subprocess, "run", side_effect=run):
                for arm in ("native", "mcp"):
                    row = trial.attempt(case, arm, output, "http://127.0.0.1:1/v1", "synthetic", judge)
                    self.assertEqual(row["status"], "PASS", row)
                    self.assertTrue(row["stable"])
                    self.assertEqual(row["connected"], arm == "mcp")
                    inputs = json.loads((output / (case.name + "-" + arm) / "input.json").read_text())
                    self.assertNotIn(case.held, json.dumps(inputs))
                    self.assertNotIn(case.reference, json.dumps(inputs))


if __name__ == "__main__":
    unittest.main()
