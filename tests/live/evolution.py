"""Ten cumulative changes to one Python module. Only run trusted code in isolation."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

INTRO = """Maintain stock.py in this directory. Only edit that file. Implement stock(events)
using Python's standard library. Return a fresh dict of product names to integer
quantities. Each call starts empty. Keep zero balances. Ignore unsupported events.
Preserve all earlier requirements. Do not print anything or perform I/O."""
STEPS = [
    'Add ["put", product, units]. Add the positive integer units to the balance.',
    'Add ["take", product, units]. Require positive units and enough stock. Ignore rejected events without creating keys.',
    'Add ["set", product, units]. Replace a balance with any nonnegative integer.',
    'Ignore malformed events. Require exact array lengths, nonempty string names and integer amounts. Reject booleans and floats.',
    'Allow one optional trailing nonempty string request ID. Ignore an ID already accepted in this call. Rejections never consume IDs.',
    'Strip leading and trailing whitespace from product names and casefold them. Reject blank names. IDs stay exact.',
    'Add ["move", source, destination, units] with optional ID. Transfer positive units atomically. Reject overdrafts and identical normalized names.',
    'Add ["rename", source, destination] with optional ID. Merge balances and remove the source key. Reject absent or identical sources.',
    'Add ["undo"] without an ID. Reverse the last accepted operation and release its ID. Ignore undo on empty history. Rejected events never enter history.',
    'Add ["batch", operations] without an ID. Accept a nonempty list of ordinary operations only if all succeed in order. Roll back quantities and IDs on any rejection. Forbid inner batch and undo. One undo reverses the entire batch.',
]

# Inputs are sent to the candidate. Expected outputs stay in the parent.
CASES = [
    [([], {}), ([["put", "a", 2], ["put", "a", 3], ["put", "b", 1]], {"a": 5, "b": 1})],
    [([["put", "a", 4], ["take", "a", 4]], {"a": 0}),
     ([["take", "z", 1], ["put", "a", 2], ["take", "a", 3]], {"a": 2})],
    [([["put", "a", 2], ["set", "a", 1]], {"a": 1}), ([["set", "b", 0]], {"b": 0})],
    [([None, [], ["put"], ["take", "x"], ["put", "", 2], ["set", 1, 2]], {}),
     ([["put", "a", True], ["set", "b", 2.5], ["put", "z", 0], ["set", "x", -1]], {})],
    [([["put", "x", 2, "id"], ["set", "y", 9, "id"]], {"x": 2}),
     ([["take", "z", 1, "id"], ["put", "a", 1, "id"], ["put", "x", 1, ""]], {"a": 1})],
    [([["put", " A ", 2, "I"], ["take", "a", 1, "i"], ["set", " ", 1]], {"a": 1}),
     ([["set", "Straße", 3], ["put", "STRASSE", 2]], {"strasse": 5})],
    [([["put", "a", 3], ["move", "A", "b", 2, "m"], ["move", "b", "a", 1, "m"]], {"a": 1, "b": 2}),
     ([["set", "a", 1], ["move", "a", "z", 2], ["move", "a", " A", 1, "x"], ["put", "a", 2, "x"]], {"a": 3})],
    [([["set", "a", 3], ["put", "b", 2], ["rename", " A", "B"]], {"b": 5}),
     ([["rename", "a", "x", "r"], ["set", "a", 0], ["rename", "a", "y", "r"]], {"y": 0})],
    [([["undo"], ["put", "a", 2, "p"], ["take", "a", 3], ["undo"], ["put", "b", 1, "p"]], {"b": 1}),
     ([["put", "a", 3], ["move", "a", "b", 1], ["rename", "b", "a"], ["undo"], ["undo"]], {"a": 3})],
    [([["batch", [["put", "a", 2], ["move", "a", "b", 1]]]], {"a": 1, "b": 1}),
     ([["batch", [["put", "a", 1, "x"], ["take", "a", 2]]], ["put", "b", 2, "x"]], {"b": 2}),
     ([["put", "z", 1], ["batch", [["set", "a", 2, "i"], ["rename", "a", "b"]]], ["undo"], ["put", "c", 2, "i"]], {"z": 1, "c": 2}),
     ([["put", "x", 1], ["batch", [["undo"]]], ["batch", [["batch", [["put", "a", 1]]]]]], {"x": 1})],
]

RUNNER = """
import json, runpy, sys
stock = runpy.run_path("stock.py")["stock"]
for events in json.load(sys.stdin):
    try:
        value = stock(events)
        if type(value) is not dict or any(type(k) is not str or type(v) is not int for k, v in value.items()):
            value = None
        print(json.dumps(value))
    except Exception:
        print("null")
"""


def prompt(step):
    return INTRO + "\n" + "\n".join(
        f"{i}. {text}" for i, text in enumerate(STEPS[:step], 1)
    ) + "\n"


def grade(source, step):
    cases = [(f"{i}.{j}", data, expected) for i, group in enumerate(CASES[:step], 1)
             for j, (data, expected) in enumerate(group, 1)]
    with tempfile.TemporaryDirectory() as folder, tempfile.TemporaryFile() as output:
        Path(folder, "stock.py").write_bytes(source)
        error = None
        try:
            result = subprocess.run(
                [sys.executable, "-I", "-B", "-c", RUNNER], cwd=folder,
                input=json.dumps([data for _, data, _ in cases]).encode(),
                stdout=output, stderr=subprocess.DEVNULL, timeout=10, check=False,
            )
            output.seek(0)
            raw = output.read(65537)
            if result.returncode or len(raw) > 65536 or len(raw.splitlines()) != len(cases):
                raise ValueError("invalid output")
            values = [json.loads(line) for line in raw.splitlines()]
        except subprocess.TimeoutExpired:
            error = "timeout"
        except (ValueError, RecursionError):
            error = "invalid_result"
    passed = [] if error else [
        case for (case, _, expected), actual in zip(cases, values, strict=True)
        if isinstance(actual, dict) and all(type(n) is int for n in actual.values())
        and actual == expected
    ]
    failed = [case for case, _, _ in cases if case not in passed]
    return {"passed": passed, "failed": failed, "runner_error": error}


def gate(binary, root, *args):
    result = subprocess.run(
        [str(binary), "--root", str(root), "--json", *args],
        capture_output=True, timeout=120, check=True,
    )
    return json.loads(result.stdout)


def run(args):
    binary = args.binary.resolve(strict=True)
    snapshots = args.snapshots.resolve(strict=True) if args.snapshots else None
    args.out.mkdir(parents=True, exist_ok=False)
    previous = set()
    rows = []
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        module = root / "stock.py"
        module.write_text("def stock(events):\n    return {}\n", encoding="utf-8")
        for step, requirement in enumerate(STEPS, 1):
            gate(binary, root, "begin", "--title", f"Stock {step}",
                 "--requirement", requirement, "--acceptance", "Preserve all earlier cases",
                 "--scope", "stock.py")
            if snapshots:
                candidate = snapshots / f"{step:02}.py"
                if candidate.is_symlink() or candidate.stat().st_size > 262144:
                    raise ValueError(f"Invalid candidate at step {step}")
                source = candidate.read_bytes()
            else:
                # The agent sees its previous solution and cumulative spec, never the grader files.
                with tempfile.TemporaryDirectory() as work:
                    candidate = Path(work, "stock.py")
                    candidate.write_bytes(module.read_bytes())
                    subprocess.run(args.agent, cwd=work, input=prompt(step).encode(),
                                   timeout=600, check=True, stdout=subprocess.DEVNULL)
                    if candidate.is_symlink() or candidate.stat().st_size > 262144:
                        raise ValueError(f"Invalid candidate at step {step}")
                    source = candidate.read_bytes()
            (args.out / f"{step:02}.py").write_bytes(source)
            module.write_bytes(source)
            snapshot = gate(binary, root, "record-review")
            result = grade(source, step)
            passed = set(result["passed"])
            row = {
                "step": step, "source_sha256": hashlib.sha256(source).hexdigest(),
                "regressions": sorted(previous - passed),
                "new_feature_passed": not any(c.startswith(f"{step}.") for c in result["failed"]),
                "all_passed": not result["failed"], **result,
                "metrics": snapshot["recorded"]["metrics"], "delta": snapshot["latest_delta"],
            }
            previous = passed
            rows.append(row)
            with (args.out / "steps.jsonl").open("a", encoding="utf-8") as stream:
                stream.write(json.dumps(row) + "\n")
            print(f"Step {step}: {len(passed)} passed, {len(row['failed'])} failed", flush=True)
    summary = {
        "schema": 1, "completed_steps": len(rows),
        "green_steps": sum(row["all_passed"] for row in rows),
        "regressions": sum(len(row["regressions"]) for row in rows),
        "final_passed": rows[-1]["all_passed"], "steps": rows,
    }
    (args.out / "report.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    return 0 if all(row["all_passed"] for row in rows) else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prompt", type=int, choices=range(1, len(STEPS) + 1))
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--allow-execution", action="store_true")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--snapshots", type=Path, help="Directory with 01.py through 10.py")
    mode.add_argument("--agent", nargs=argparse.REMAINDER, help="Explicit agent command, last option")
    args = parser.parse_args()
    if args.prompt:
        print(prompt(args.prompt))
        return 0
    if not (args.allow_execution and args.binary and args.out and (args.snapshots or args.agent)):
        parser.error("Choose --prompt N, or --allow-execution --binary EXE --out NEW_DIR and --snapshots DIR or --agent COMMAND")
    return run(args)


if __name__ == "__main__":
    raise SystemExit(main())
