"""Exercise the release server over stdio. Pass --binary to check a saved build."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from automation import session


BINARY = Path(__file__).resolve().parents[1] / "target/release" / (
    "slopgate.exe" if os.name == "nt" else "slopgate"
)


class RecoveryTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.source = self.root / "api.py"
        self.source.write_bytes(b"alpha = 1\nbeta = 1\n")

    def test_reuse_hash_from_conflict_preserves_prior_edit(self):
        with session(BINARY, self.root) as (call, _, __):
            call("begin_task", title="Change both values", scope=["api.py"])
            old = call("inspect", path="api.py")["expected_hash"]
            call("patch_exact", path="api.py", expected_hash=old,
                 search="alpha = 1", replace="alpha = 2")
            edit = dict(path="api.py", search="beta = 1", replace="beta = 3")
            conflict = call("patch_exact", fail=True, expected_hash=old, **edit)
            self.assertEqual(self.source.read_bytes(), b"alpha = 2\nbeta = 1\n")
            self.assertEqual(conflict["code"], "hash_conflict")
            self.assertEqual(conflict.get("category"), "edit_conflict")
            self.assertIs(conflict.get("retryable"), True)
            self.assertIn("hash", conflict["recovery_guidance"])
            page, = conflict["review_before_retry"]
            self.assertEqual(page["path"], "api.py")
            self.assertEqual(page["expected_hash"], hashlib.sha256(self.source.read_bytes()).hexdigest())
            call("patch_exact", expected_hash=page["expected_hash"], **edit)
            self.assertEqual(self.source.read_bytes(), b"alpha = 2\nbeta = 3\n")

    def test_external_edits_remain_protected(self):
        with session(BINARY, self.root) as (call, _, __):
            call("begin_task", title="Change beta", scope=["api.py"])
            old = call("inspect", path="api.py")["expected_hash"]
            self.source.write_bytes(b"alpha = 4\nbeta = 1\n")
            result = call("patch_exact", fail=True, path="api.py", expected_hash=old,
                          search="beta = 1", replace="beta = 3")
            self.assertEqual(result["code"], "user_edit")
            self.assertIs(result.get("retryable"), False)
            self.assertEqual(self.source.read_bytes(), b"alpha = 4\nbeta = 1\n")

    def test_opencode_receives_text_recovery_and_current_version(self):
        requests = [
            dict(id=1, method="initialize", params=dict(protocolVersion="2025-11-25",
                 capabilities={}, clientInfo=dict(name="opencode", version="2", model="sample"))),
            dict(method="notifications/initialized", params={}),
            dict(id=2, method="tools/call", params=dict(name="begin_task", arguments=dict(
                title="Change beta", requirements=["Preserve alpha"], acceptance=["Run tests"],
                scope=["api.py"]))),
            dict(id=3, method="tools/call", params=dict(name="patch_exact", arguments=dict(
                path="api.py", expected_hash="0" * 64, search="beta = 1", replace="beta = 3"))),
        ]
        lines = "".join(json.dumps(dict(jsonrpc="2.0", **row)) + "\n" for row in requests)
        proc = subprocess.run(
            [BINARY, "--root", self.root, "serve"], input=lines, capture_output=True,
            text=True, encoding="utf8", timeout=20, check=True,
            env={k: v for k, v in os.environ.items() if not k.startswith("SLOPGATE_")},
        )
        replies = {r["id"]: r["result"] for r in map(json.loads, proc.stdout.splitlines()) if "id" in r}
        self.assertFalse(replies[2]["isError"])
        self.assertTrue(replies[3]["isError"])
        self.assertNotIn("structuredContent", replies[3])
        text = replies[3]["content"][0]["text"]
        self.assertIn("hash_conflict", text)
        self.assertIn("expected_hash=" + hashlib.sha256(self.source.read_bytes()).hexdigest(), text)
        self.assertIn("Recovery:", text)
        detected = replies[1]["client_detection"]
        self.assertEqual(detected["harness"], "opencode")
        self.assertEqual(detected["model"], "sample")
        self.assertTrue(detected["capabilities"]["text_only"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=BINARY)
    BINARY = parser.parse_args().binary.resolve(strict=True)
    unittest.main(argv=[__file__], verbosity=2)
