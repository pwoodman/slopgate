"""Exercise search, caller discovery and the edit handoff over real MCP stdio."""

import hashlib
import sys
import tempfile
import unittest
from pathlib import Path

import automation
from latency import session


class Navigation(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.write("src/a.py", "def subtotal(): pass\ndef total_tax(): pass\n")
        self.write(
            "src/api.py",
            "".join(f"def aux{i}(): pass\n" for i in range(9))
            + "def total(n):\n    return n + 42\n",
        )
        self.write("src2/other.py", "def total(): pass\n")
        self.write("src/use.py", "from .api import total\ndef pay(): return total(4)\n")
        self.write(
            "tests/test_api.py", "from src.api import total\nassert total(0) == 42\n"
        )
        self.write("noise.py", "print(total(999))\n")
        self.write(".slopgateignore", "hidden.py\n")
        self.write(
            "hidden.py",
            "from src.api import total\ndef total_hidden(): return total(99)\n",
        )

    def write(self, path, source):
        dest = self.root / path
        dest.parent.mkdir(exist_ok=True, parents=True)
        dest.write_text(source, encoding="utf-8")

    def connect(self, **env):
        send = self.enterContext(session(BINARY, self.root, env))
        return lambda tool, **args: send("tools/call", name=tool, arguments=args)[0]

    def test_search(self):
        call = self.connect()
        args = {"query": "total", "subdir": "src", "max_lines": 1}
        page = call("repo_map", **args)["structuredContent"]
        self.assertEqual(page["total_matches"], 3)
        first = page["lines"][0]
        self.assertEqual(
            (first["path"], first["symbol"], first["start"]),
            ("src/api.py", "total", 10),
        )
        self.assertNotIn("42", str(first))
        inspected = call(
            "inspect", path=first["path"], start=first["start"], end=first["end"]
        )["structuredContent"]
        self.assertIn("return n + 42", inspected["text"])
        self.assertEqual(
            inspected["expected_hash"],
            hashlib.sha256((self.root / first["path"]).read_bytes()).hexdigest(),
        )
        cursor = page["next_cursor"]
        rest = call("repo_map", query="total", subdir="src", cursor=cursor)[
            "structuredContent"
        ]
        self.assertEqual(
            [row["symbol"] for row in rest["lines"]], ["total_tax", "subtotal"]
        )
        self.assertIsNone(rest["next_cursor"])
        for invalid in [
            {"query": "other", "cursor": cursor},
            {"query": "total", "cursor": cursor},
            {"query": "total", "cursor": "v1:1"},
            {"query": "  "},
            {"query": "x" * 129},
        ]:
            with self.assertRaises(ValueError):
                call("repo_map", **invalid)
        self.write("src/api.py", "def changed(): pass\n")
        with self.assertRaisesRegex(ValueError, "stale_cursor"):
            call("repo_map", **args, cursor=cursor)
        self.assertEqual(
            call("repo_map", query="total_hidden")["structuredContent"]["lines"], []
        )
        self.assertIn(
            "symbols", call("repo_map", subdir="src/")["structuredContent"]["lines"][0]
        )

    def test_discovery(self):
        call = self.connect()
        args = {"kind": "symbol", "target": "src/api.py", "symbol": "total"}
        plain = call("probe", **args)["structuredContent"]
        self.assertEqual(plain["caller_matches"], 0)
        self.assertNotIn("discovery", plain)
        result = call("probe", **args, discover=True, also=["src/use.py"])[
            "structuredContent"
        ]
        self.assertFalse(result["gate_evidence"])
        self.assertEqual(
            [r["path"] for r in result["possible_callers"]],
            ["src/use.py", "tests/test_api.py"],
        )
        self.assertEqual(len(result["scanned"]), 3)
        self.assertEqual(result["discovery"]["scanned"], 1)
        self.write("src/use.py", "def pay(): pass\n")
        self.write("tests/test_api.py", "from src.api import total\nif (\n")
        partial = call("probe", **args, discover=True)["structuredContent"]
        self.assertEqual(partial["caller_matches"], 0)
        self.assertEqual(partial["discovery"]["skipped"], 1)
        self.assertTrue(partial["truncated"])
        with self.assertRaises(ValueError):
            call("probe", **args, discover=True, also=["tests/test_api.py"])
        with self.assertRaises(ValueError):
            call("probe", kind="health", target="src/api.py", discover=True)

    def test_text_and_budget(self):
        call = self.connect(SLOPGATE_TEXT_ONLY="1", SLOPGATE_COMPACT="1")
        for i in range(6):
            self.write(f"src/client{i}.py", "from .api import total\nprint(total(1))\n")
        reply = call("repo_map", query="TOTAL", max_lines=1)
        self.assertNotIn("structuredContent", reply)
        text = reply["content"][0]["text"]
        for fragment in ("src/api.py:10", "total", "next_cursor="):
            self.assertIn(fragment, text)
        self.assertIn(
            "0 matches", call("repo_map", query="no_such")["content"][0]["text"]
        )
        report = call(
            "probe", kind="symbol", target="src/api.py", symbol="total", discover=True
        )["content"][0]["text"]
        self.assertIn("tests/test_api.py", report)
        self.assertIn('"truncated":true', report)
        self.assertIn('"omitted":5', report)
        self.assertNotIn("hidden.py", report)

    def test_large_result_pages_and_filters(self):
        self.write(
            "src/lots.py",
            "".join(f"def item_{i:03}(): return {i}\n" for i in range(100)),
        )
        call = self.connect()
        args = {"query": "item_", "subdir": "./src/", "max_lines": 500}
        seen = []
        for _ in range(100):
            page = call("repo_map", **args)["structuredContent"]
            self.assertEqual(page["total_matches"], 100)
            self.assertGreater(len(page["lines"]), 0)
            self.assertLess(len(page["lines"]), 100)
            seen.extend(r["symbol"] for r in page["lines"])
            self.assertEqual(page["remaining_matches"], 100 - len(seen))
            if not page["next_cursor"]:
                break
            args["cursor"] = page["next_cursor"]
        self.assertEqual(seen, [f"item_{i:03}" for i in range(100)])
        for bad in ("../src", "/"):
            with self.assertRaises(ValueError):
                call("repo_map", query="item", subdir=bad)

    def test_multilingual_and_redaction(self):
        self.write("src/price.ts", "export function total<T>(n: T) { return n; }\n")
        self.write(
            "src/bill.ts",
            "import { total } from './price';\nexport const due = total<number>(8);\n",
        )
        self.write(
            "src/secret.ts",
            "import { total } from './price';\n"
            "const password = 'do_not_disclose';\ntotal(password);\n",
        )
        self.write("src/value.rs", "pub fn total(n: i32) -> i32 { n }\n")
        call = self.connect(SLOPGATE_COMPACT="1")
        hits = call("repo_map", query="total", subdir="src")["structuredContent"][
            "lines"
        ]
        self.assertEqual(
            {h["language"] for h in hits if h["symbol"] == "total"},
            {"python", "rust", "typescript"},
        )
        reply = call(
            "probe", kind="symbol", target="src/price.ts", symbol="total", discover=True
        )
        self.assertNotIn("do_not_disclose", str(reply))
        result = reply["structuredContent"]
        self.assertEqual(result["discovery"]["skipped"], 1)
        self.assertEqual(
            result["discovery"]["files"], [{"path": "src/bill.ts", "via": "import"}]
        )
        self.assertEqual(result["possible_callers"][0]["example"], "total<number>(8)")
        self.assertTrue(result["truncated"])

    def test_catalog_and_no_match(self):
        with session(BINARY, self.root, {"SLOPGATE_COMPACT": "1"}) as send:
            catalog = {item["name"]: item for item in send("tools/list")[0]["tools"]}
            for name, key in [("repo_map", "query"), ("probe", "discover")]:
                self.assertIn(key, catalog[name]["inputSchema"]["properties"])
                self.assertTrue(catalog[name]["annotations"]["readOnlyHint"])
        call = self.connect()
        reply = call("repo_map", query="unknown_name")
        self.assertEqual(reply["structuredContent"]["total_matches"], 0)
        self.assertFalse(reply["structuredContent"]["gate_evidence"])
        self.assertIsNone(reply["structuredContent"]["next_cursor"])
        with self.assertRaises(ValueError):
            call(
                "probe",
                kind="symbol",
                target="hidden.py",
                symbol="total_hidden",
                discover=True,
            )

    def test_repair_from_search_to_fresh_acceptance(self):
        project = self.root / "task"
        automation.write(
            project,
            {
                "price.py": "def fee(units):\n    return units - 1\n",
                "test_price.py": (
                    "import unittest\nfrom price import fee\n"
                    "class Prices(unittest.TestCase):\n"
                    "    def test_many(self): self.assertEqual(fee(5), 6)\n"
                ),
            },
        )
        with automation.session(BINARY, project, timeout=60) as (call, _, __):
            (hit,) = call("repo_map", query="fee")["lines"]
            context = call(
                "probe",
                kind="symbol",
                target=hit["path"],
                symbol=hit["symbol"],
                discover=True,
            )
            caller = context["possible_callers"][0]["path"]
            self.assertEqual(caller, "test_price.py")
            call(
                "begin_task",
                title="Add the fixed fee",
                scope=[hit["path"], caller],
                acceptance=["Zero units cost one and five units cost six"],
            )
            tests = call("inspect", path=caller)
            call(
                "patch_exact",
                path=caller,
                expected_hash=tests["expected_hash"],
                append="    def test_zero(self):\n        self.assertEqual(fee(0), 1)\n",
            )
            argv = ["python", "-m", "unittest"]
            failed = call("run_smart", argv=argv)
            self.assertEqual(failed["test_failed"], 2)
            page = call("inspect", path=hit["path"], start=hit["start"], end=hit["end"])
            call(
                "patch_exact",
                path=hit["path"],
                expected_hash=page["expected_hash"],
                search="return units - 1",
                replace="return units + 1",
            )
            final = call("run_smart", argv=argv, verify=True, finish=True)
            self.assertEqual(final["test_passed"], 2)
            self.assertEqual(final["verification"]["status"], "PASS", final)
            self.assertEqual(final.get("finish", {}).get("status"), "PASS", final)


if __name__ == "__main__":
    BINARY = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()
