"""Offline contract tests for the exploration comparison harness."""
import json
import re
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import exploration_trial as trial


def reply(name=None, args=None):
    message = {"role": "assistant", "content": None}
    if name:
        message["tool_calls"] = [{"id": "tool-1", "type": "function",
                                  "function": {"name": name, "arguments": json.dumps(args)}}]
    else:
        message["content"] = "Done."
    return {"choices": [{"message": message, "finish_reason": "tool_calls" if name else "stop"}],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1}}


class ExplorationHarnessTests(unittest.TestCase):
    def test_retry_retains_failures_and_refuses_incompatible_inputs(self):
        case = {"id": "sample", "source": "starter"}
        plan = {"model": "test", "endpoint": "test", "binary_sha256": "123",
                "planned_pairs": 1, "context": "navigation"}
        row = {"case": "sample", "source_sha256": trial.sha(("starter" + trial.PADDING).encode()),
               "arm": "native", "status": "FAIL", "error": None}
        lost = {**row, "arm": "mcp", "status": "INCOMPLETE", "error": "provider_URLError"}
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            for entry in [row, lost]:
                (folder / f"sample-{entry['arm']}.json").write_text(json.dumps({"result": entry}))
            (folder / "results.json").write_text(json.dumps({**plan, "results": [row, lost]}))
            kept = trial.previous_attempts(folder, plan, [case])
            self.assertEqual(set(kept), {("sample", "native")})
            self.assertEqual(kept[("sample", "native")][0], row)
            self.assertEqual(plan["retry"]["interrupted"], [lost])
            for mismatch in [{"context": "outline"}, {"binary_sha256": "456"}]:
                with self.assertRaises(ValueError):
                    trial.previous_attempts(folder, {**plan, **mismatch}, [case])
            with self.assertRaises(ValueError):
                trial.previous_attempts(folder, plan, [{**case, "source": "changed"}])

    def test_navigation_uses_public_callers_without_exposing_reference_or_reserved_tests(self):
        case = {"id": "mock", "kind": "coordinated", "module": "mock",
                "source": "class Item:\n    def fee(self, x):\n        return x\n",
                "public": "from mock import Item\nassert Item().fee(3) == 4\n",
                "reference": "reserved_reference_marker", "held": "private_test_marker",
                "spec": "Add one."}
        with tempfile.TemporaryDirectory() as out:
            requests = []
            def ask(_key, messages, _tools):
                requests.append([m["content"] for m in messages])
                return reply()
            grade = {"passed": False, "narrow": True, "details": []}
            with patch.object(trial, "request", side_effect=ask), patch.object(trial, "grade", return_value=grade):
                native, mcp = [trial.attempt("unused", None, case, arm, Path(out), navigation=True)
                               for arm in ("native", "mcp")]
            self.assertEqual(requests[0], requests[1][:2])
            self.assertNotIn("automatic_calls", native)
            self.assertEqual({c["name"] for c in mcp["automatic_calls"]}, {"repo_map", "probe"})
            context, = mcp["navigation_context"]
            self.assertEqual(context["symbol"], "Item.fee")
            self.assertEqual(context["possible_callers"][0]["path"], "test_mock.py")
            self.assertIn("Item().fee(3)", requests[1][-1])
            for text in [case["held"], case["reference"], "padding_159"]:
                self.assertNotIn(text, str(requests))

    def test_native_and_real_mcp_edits_with_mock_model(self):
        case = {"id": "mock", "kind": "coordinated", "source": "def f():\n    return 0\n",
                "reference": "def f():\n    return 1\n", "public": "import unittest\n",
                "held": "import unittest\n", "spec": "Return one.", "module": "mock"}
        for arm in ("native", "mcp"):
            with self.subTest(arm=arm), tempfile.TemporaryDirectory() as out:
                counter = 0
                def ask(_key, messages, _tools):
                    nonlocal counter
                    counter += 1
                    if counter == 1:
                        return reply("inspect" if arm == "mcp" else "read_file", {"path": "mock.py"})
                    if counter == 2:
                        args = {"path": "mock.py", "search": "return 0", "replace": "return 1"}
                        if arm == "mcp":
                            args["expected_hash"] = re.search(r"expected_hash=([0-9a-f]+)", messages[-1]["content"])[1]
                        return reply("patch_exact" if arm == "mcp" else "edit_file", args)
                    return reply()
                grade = {"passed": True, "narrow": True, "details": []}
                with patch.object(trial, "request", side_effect=ask), patch.object(trial, "grade", return_value=grade):
                    row = trial.attempt("not-a-key", None, case, arm, Path(out))
                self.assertEqual(row["status"], "PASS", row)
                self.assertEqual(row["invalid_calls"], 0)
                self.assertEqual(row["exploration_bytes"], 0)
                self.assertTrue(row["padding_unchanged"])

    def test_known_paths_skip_prefill_and_reuse_only_unchanged_reads(self):
        case = {"id": "mock", "kind": "coordinated", "source": "def f():\n    return 0\n",
                "public": "import unittest\n", "spec": "Return one.", "module": "mock"}
        read = reply("read_file", {"path": "mock.py", "end": 2})
        edit = reply("edit_file", {"path": "mock.py", "search": "return 0", "replace": "return 1"})
        with tempfile.TemporaryDirectory() as out, patch.object(trial, "grade", return_value={"passed": True, "narrow": True}):
            for outline in (False, True):
                with patch.object(trial, "request", side_effect=[read, read, edit, read, reply()]):
                    row = trial.attempt("unused", None, case, "mcp", Path(out), outline=outline)
                self.assertEqual(row["exploration_bytes"] > 0, outline)
                self.assertEqual(row["repeated_reads"], 1)
                trace = json.loads(Path(out, "mock-mcp.json").read_bytes())["trace"]
                results = [event["result"] for event in trace if event.get("tool") == "read_file"]
                self.assertIn("return 0", results[0])
                self.assertEqual("Reuse" in results[1], not outline)
                self.assertIn("return 1", results[2])


if __name__ == "__main__":
    unittest.main()
