"""Reproduce the suggestion benchmark with Python and Node, without an LLM."""
import json
from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests/live/paired"))
from public_repairs import populate


class PublicSuggestions(unittest.TestCase):
    def test_visible_examples_only(self):
        inputs = []
        references = {}

        def collect(signature, doc, broken, correct, public, grid):
            name = signature.split("(")[0]
            self.assertNotIn(name, references)

            def function(body):
                return ["def " + signature + ":"] + ["    " + line for line in body.splitlines()]

            source, reference = function(broken), function(correct)

            def fixture(rows):
                # Only the fixed fixture definitions run. The returned patches
                # are compared as text and never executed by this test.
                scope = {"__builtins__": {
                    "min": min, "max": max, "abs": abs, "len": len,
                    "sum": sum, "sorted": sorted,
                }}
                exec("\n".join(rows), scope)
                return scope[name]

            starter, oracle = fixture(source), fixture(reference)
            self.assertTrue(any(starter(*x) != oracle(*x) for x in public), name)
            self.assertGreater(sum(x not in public for x in grid), 10)
            public.sort(key=lambda x: starter(*x) == oracle(*x))
            caller = "\n".join(f"self.assertEqual({name}{x!r}, {oracle(*x)!r})" for x in public)
            inputs.append((source, dict(symbol=name, line=2, end=len(source)), caller))
            references[name] = reference

        populate(collect)
        self.assertEqual(len(inputs), 70)
        program = """
            import {readFileSync} from "node:fs"
            import {suggest} from "./install/opencode-v2/suggestions.js"
            const inputs=JSON.parse(readFileSync(0,"utf8"))
            console.log(JSON.stringify(inputs.map(([src,range,tests])=>suggest(src,range,tests))))
        """
        output = subprocess.check_output(
            ["node", "--input-type=module", "-e", program],
            input=json.dumps(inputs).encode(), cwd=ROOT,
        )
        answers = json.loads(output)
        self.assertEqual(len(answers), len(inputs))
        proposed = 0
        for (source, scope, _), edits in zip(inputs, answers):
            if edits is None:
                continue
            proposed += 1
            name = scope["symbol"]
            with self.subTest(name=name):
                self.assertIn(len(edits), (1, 2))
                for edit in edits:
                    self.assertTrue(2 <= edit["line"] <= len(source))
                    index = edit["line"] - 1
                    row = source[index]
                    source[index] = row[:len(row) - len(row.lstrip())] + edit["body"]
                self.assertEqual(source, references[name])
        self.assertGreaterEqual(proposed, 63)
        print(f"{proposed}/{len(inputs)} proposed, {len(inputs) - proposed} abstained")


if __name__ == "__main__":
    unittest.main()
