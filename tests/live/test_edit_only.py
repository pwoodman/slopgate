"""End-to-end checks for command-disabled OpenCode sessions against the release."""

import hashlib
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import bench


class EditOnlyTests(unittest.TestCase):
    def test_edit_guard_retry_and_verification(self):
        binary = bench.BINARY.resolve()
        env = {k: v for k, v in os.environ.items() if not k.startswith("SLOPGATE_")}
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "project"
            root.mkdir()
            file = root / "calc.py"
            file.write_bytes(b"def twice(x): return x\n")
            sha = hashlib.sha256(file.read_bytes()).hexdigest()
            subprocess.run(
                [binary, "--root", root, "init"],
                env=env,
                check=True,
                capture_output=True,
                timeout=10,
            )
            policy = json.loads((root / ".slopgate/policy.json").read_bytes())
            policy["allowed_commands"] = []
            guard = root.parent / "policy.json"
            guard.write_text(json.dumps(policy))
            env["SLOPGATE_POLICY"] = str(guard)
            edit = {
                "path": "calc.py",
                "search": "return x",
                "replace": "return 2*x",
                "expected_hash": sha,
            }
            denied = dict(
                edit, finish=True, verify=True, run=["python", "-m", "unittest"]
            )
            frames = [
                {
                    "id": 0,
                    "method": "initialize",
                    "params": {
                        "clientInfo": {"name": "opencode", "version": "1.19.6"},
                        "protocolVersion": "2025-11-25",
                        "capabilities": {},
                    },
                },
                {"method": "notifications/initialized"},
                {"id": 1, "method": "tools/list", "params": {}},
            ]
            calls = [
                (
                    "begin_task",
                    {
                        "title": "fix twice",
                        "requirements": ["double x"],
                        "acceptance": ["twice(3) is 6"],
                        "scope": ["calc.py"],
                    },
                ),
                ("patch_exact", denied),
                ("patch_exact", denied),
                ("patch_exact", dict(edit, expected_hash="invalid")),
                ("patch_exact", edit),
                ("verify_slop", {}),
                ("verify_slop", {}),
                ("finish_task", {}),
            ]
            for seq, (name, args) in enumerate(calls, 2):
                frames.append(
                    {
                        "id": seq,
                        "method": "tools/call",
                        "params": {"name": name, "arguments": args},
                    }
                )
            raw = "".join(json.dumps(dict(f, jsonrpc="2.0")) + "\n" for f in frames)
            proc = subprocess.run(
                [binary, "--root", root, "serve"],
                input=raw.encode(),
                env=env,
                capture_output=True,
                check=True,
                timeout=20,
            )
            results = {
                r["id"]: r["result"]
                for r in map(json.loads, proc.stdout.splitlines())
                if "id" in r
            }
            tools = {t["name"]: t for t in results[1]["tools"]}
            self.assertNotIn("run_smart", tools)
            schema = tools["patch_exact"]["inputSchema"]
            self.assertIn("expected_hash", schema["required"])
            self.assertTrue(
                {"search", "replace", "append"} <= schema["properties"].keys()
            )

            def text(i):
                return results[i]["content"][0]["text"]

            self.assertFalse(results[2]["isError"], text(2))
            for i in (3, 4, 5):
                self.assertTrue(results[i]["isError"])
            self.assertIn("Stop retrying", text(4))
            self.assertIn(sha, text(5))
            self.assertFalse(results[6]["isError"], text(6))
            self.assertEqual(file.read_bytes(), b"def twice(x): return 2*x\n")
            self.assertIn("Test execution disabled", text(7))
            self.assertIn("Stop repeating", text(8))
            self.assertNotIn("run_smart", text(7))
            self.assertTrue(results[9]["isError"], text(9))


if __name__ == "__main__":
    unittest.main()
