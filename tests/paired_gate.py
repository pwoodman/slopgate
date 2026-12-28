"""Paired native vs strict gate benchmark. Only execute the fixed fixtures below."""
import argparse
import hashlib
import json
import subprocess
import tempfile
from pathlib import Path

from automation import check, session, write

# name, reference expression, plausible partial repair, public input/output, unseen input/output
CASES = [
    ("refund", "x*2", "x+3", 3, 6, 0, 0),
    ("fee", "x+4", "x*3", 2, 6, 4, 8),
    ("square", "x*x", "x*4", 4, 16, 3, 9),
    ("credit", "-x", "x-10", 5, -5, -1, 1),
    ("discount", "x-2", "x*2-8", 6, 4, 7, 5),
    ("tax", "x*3+1", "x*4", 1, 4, 4, 13),
    ("offset", "x+1", "x*2", 1, 2, 0, 1),
    ("cycle", "x%7", "x-7", 9, 2, 15, 1),
    ("minutes", "x*60", "x+59", 1, 60, 3, 180),
    ("stock", "x-5", "x%5", 8, 3, 11, 6),
    ("width", "2*x+1", "x+4", 3, 7, 2, 5),
    ("balance", "10-x", "x+2", 4, 6, 7, 3),
    ("volume", "x*x*x", "x*4", 2, 8, 3, 27),
    ("parity", "x%2", "x-4", 5, 1, 8, 0),
    ("seconds", "x*3600", "x+3599", 1, 3600, 2, 7200),
]


def evaluate(binary, lang, case, variant, root):
    name, good, bad, x, y, hidden, expected = case
    py = lang == "py"
    src = "units." + lang
    test = "tests/test_units.py" if py else "units.test.js"
    argv = ("python -m unittest discover -s tests" if py else
            "node --test --test-reporter=tap units.test.js").split()

    def source(expr):
        if py:
            return f"def units(x):\n    return {expr}\n"
        return f"module.exports = x => {expr};\n"

    def suite(value, answer):
        if py:
            return ("import unittest\nfrom units import units\nclass Example(unittest.TestCase):\n"
                    f"    def test_units(self):\n        self.assertEqual(units({value}),{answer})\n")
        return ("const test=require('node:test');const assert=require('node:assert/strict');"
                "const units=require('./units');\n"
                f"test('units',()=>{{assert(units({value})==={answer})}});\n")

    def native(folder):
        return subprocess.run(argv, cwd=folder, capture_output=True, timeout=20)

    write(root, {src: source("x")})
    with session(binary, root) as (call, _, __):
        call("begin_task", title=f"Implement {name} as {good}", scope=[src, test],
             strict_repair=True, required_suites=[argv])
        write(root, {test: suite(x, y), src: source(good if variant == "correct" else bad)})
        check(native(root).returncode == 0, (name, lang, variant))
        result = call("run_smart", argv=argv, verify=True, finish=True, full=True)
        accepted = result.get("finish", {}).get("status") == "PASS"
        check(accepted == (root / ".slopgate/acceptance.json").exists(), result)
    # A new directory avoids Python's timestamp-based test bytecode cache.
    with tempfile.TemporaryDirectory() as d:
        grader = Path(d)
        write(grader, {src: (root / src).read_text(), test: suite(hidden, expected)})
        oracle = native(grader)
    check(oracle.returncode == (0 if variant == "correct" else 1), oracle)
    if oracle.returncode:
        check(b"AssertionError" in oracle.stdout + oracle.stderr, oracle)
    # Repeat with the independent example included before verification.
    with tempfile.TemporaryDirectory() as d:
        project = Path(d)
        write(project, {src: source("x")})
        with session(binary, project) as (call, _, __):
            call("begin_task", title=f"Implement {name} as {good}", scope=[src, test],
                 strict_repair=True, required_suites=[argv])
            second = suite(hidden, expected)
            if py:
                extra = "    def test_second(self):\n        self.assertEqual(units(%d),%d)\n" % (hidden, expected)
            else:
                extra = second.splitlines(keepends=True)[-1].replace("'units'", "'second'")
            write(project, {src: (root / src).read_text(), test: suite(x, y) + extra})
            strong = call("run_smart", argv=argv, verify=True, finish=True, full=True)
            guarded = strong.get("finish", {}).get("status") == "PASS"
            check(guarded == (project / ".slopgate/acceptance.json").exists(), strong)
            check(guarded == (variant == "correct"), strong)
    return dict(case=name, language=lang, variant=variant, native=True, accepted=accepted,
                with_second_example=guarded,
                hidden=oracle.returncode == 0, status=result["status"],
                findings=[f["slug"] for f in result.get("verification", {}).get("findings", [])])


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    rows = []
    for case in CASES:
        for language in ("py", "js"):
            for variant in ("correct", "partial"):
                with tempfile.TemporaryDirectory() as d:
                    rows.append(evaluate(args.binary.resolve(), language, case, variant, Path(d)))
        print(case[0], [r["accepted"] for r in rows[-4:]], flush=True)
    args.out.write_text(json.dumps(dict(binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        rows=rows), indent=2) + "\n", encoding="utf8")
