"""Real MCP integration tests for review hints and guarded no-op rejection."""

import json
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from urllib.parse import quote

import bench
from hard_cases import HARD


class Guidance(unittest.TestCase):
    def setUp(self):
        mode = patch.dict(os.environ, {"SLOPGATE_PROFILE": "repair"})
        mode.start()
        self.addCleanup(mode.stop)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.argv = bench.COMMAND.split()

    def begin(self, name):
        case = HARD[name]
        bench.prepare(self.root, case)
        self.source = case.module + ".py"
        self.scan = bench.call(
            self.root,
            "begin_task",
            goal=case.ticket,
            acceptance="fix and test",
            source=self.source,
            tests=bench.TEST,
            argv=self.argv,
        )["inspection"]

    def test_reject_noop_without_execution(self):
        self.begin("inventory")
        path = self.root / self.source
        raw = path.read_bytes()
        evidence = self.root / ".slopgate/logs"
        before = set(evidence.rglob("*"))
        with self.assertRaisesRegex(RuntimeError, "no_change"):
            bench.call(
                self.root,
                "patch_exact",
                path=self.source,
                expected_hash=self.scan["expected_hash"],
                search="def reserve(stock, lines):",
                replace="def reserve(stock, lines):",
                argv=self.argv,
            )
        self.assertEqual(raw, path.read_bytes())
        self.assertEqual(before, set(evidence.rglob("*")))

    def test_failure_and_initial_inspection_identify_normalization(self):
        self.begin("inventory")
        self.assertIn("uppercase", self.scan["review"])
        red = bench.call(
            self.root,
            "patch_exact",
            path=bench.TEST,
            expected_hash=self.scan["related"][0]["expected_hash"],
            search=bench.EMPTY,
            replace=bench.suite(HARD["inventory"].regression),
            argv=self.argv,
        )
        self.assertEqual(red["run"]["status"], "FAIL")
        self.assertIn("uppercase", red["run"]["repair_hint"])

    def test_sqlite_names_real_write_method(self):
        self.begin("webhooks")
        self.assertIn("receive inside assertRaises", self.scan["review"])

    def test_rendered_output_includes_guidance(self):
        self.begin("signed_query")
        req = {
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "begin_task",
                "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"},
                "arguments": {
                    "goal": "repair",
                    "acceptance": "pass",
                    "source": self.source,
                    "tests": bench.TEST,
                    "argv": self.argv,
                },
            },
        }
        with patch.dict(os.environ, {"SLOPGATE_TEXT_ONLY": "1"}):
            proc = subprocess.run(
                [bench.BINARY, "--root", self.root, "serve"],
                input=(json.dumps(req) + "\n").encode(),
                capture_output=True,
                timeout=20,
                check=True,
            )
        result = json.loads(proc.stdout)["result"]
        output = result["content"][0]["text"]
        self.assertIn("-._~", output)
        pair = re.search(r"raw values '([^']+)' and '([^']+)'", output)
        self.assertIsNotNone(pair)
        left, right = pair.groups()
        self.assertLess(left, right)
        self.assertGreater(quote(left, safe=""), quote(right, safe=""))
        self.assertIn(quote(right, safe=""), output)


if __name__ == "__main__":
    unittest.main()
