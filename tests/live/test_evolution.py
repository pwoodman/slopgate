"""Exercise the packaged evolution driver with a trusted reference and a regression."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile


# This fixture deliberately favors a simple copy of the previous state over speed.
# Each snapshot enables just the operations introduced through its round.
REFERENCE = '''
def apply(event, state):
    if not isinstance(event, list) or not event or not isinstance(event[0], str):
        return None
    op, *fields = event
    introduced = {"put": 1, "take": 2, "set": 3, "move": 7, "rename": 8}
    if introduced.get(op, 99) > STEP:
        return None
    balances, ids = state
    balances = balances.copy()
    count = 3 if op == "move" else 2
    if len(fields) == count + 1 and STEP >= 5:
        key = fields.pop()
        if not isinstance(key, str) or not key or key in ids:
            return None
        ids = ids | {key}
    if len(fields) != count:
        return None
    if op != "rename":
        units = fields.pop()
        if type(units) is not int or units < (0 if op == "set" else 1):
            return None
    if any(not isinstance(name, str) or not name.strip() for name in fields):
        return None
    if STEP >= 6:
        fields = [name.strip().casefold() for name in fields]
    name = fields[0]
    if len(fields) == 2 and name == fields[1]:
        return None
    if op == "rename":
        if name not in balances:
            return None
        balances[fields[1]] = balances.get(fields[1], 0) + balances.pop(name)
    elif op == "set":
        balances[name] = units
    elif op == "put":
        balances[name] = balances.get(name, 0) + units
    else:
        if balances.get(name, 0) < units:
            return None
        balances[name] -= units
        if op == "move":
            balances[fields[1]] = balances.get(fields[1], 0) + units
    return balances, ids


def stock(events):
    states = [({}, set())]
    for event in events:
        if STEP >= 9 and event == ["undo"]:
            if len(states) > 1:
                states.pop()
            continue
        items = [event]
        if STEP >= 10 and isinstance(event, list) and len(event) == 2 and event[0] == "batch":
            items = event[1]
            if not isinstance(items, list) or not items:
                continue
        current = states[-1]
        for item in items:
            current = apply(item, current)
            if current is None:
                break
        else:
            states.append(current)
    return states[-1][0]
'''


def check(binary, driver):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        project = root / "review"
        project.mkdir()
        source_file = project / "stock.py"
        source_file.write_text("def stock(events): return {}\n", encoding="utf-8")

        def cli(*args):
            return json.loads(subprocess.check_output(
                [binary, "--root", project, "--json", *args], timeout=30))

        cli("begin", "--title", "Review", "--scope", "stock.py", "--requirement", "Track stock",
            "--acceptance", "Start empty")
        source_file.write_text("STEP = 10\n" + REFERENCE, encoding="utf-8")
        review = cli("report", "--kind", "change_review", "--target", "stock.py")
        if (not review["advisory_only"] or review["changed_files"] != 1
                or review["review_first"][0]["path"] != "stock.py"
                or review["evidence"]["accepted_suites"] != 0):
            raise AssertionError(review)
        cli("record-review")
        if cli("report", "--kind", "review_history")["recorded_tasks"] != 1:
            raise AssertionError("Missing saved review")

        inputs = root / "snapshots"
        inputs.mkdir()
        for step in range(1, 11):
            (inputs / f"{step:02}.py").write_text(f"STEP = {step}\n" + REFERENCE, encoding="utf-8")
        command = [sys.executable, "-I", str(driver), "--binary", str(binary),
                   "--snapshots", str(inputs), "--out"]
        denied = subprocess.run([*command, str(root / "denied")], capture_output=True, timeout=15)
        if denied.returncode != 2 or (root / "denied").exists():
            raise AssertionError("Explicit permission must be required before replay")

        def replay(label, expected):
            out = root / label
            process = subprocess.run([*command, str(out), "--allow-execution"], timeout=120)
            report = json.loads((out / "report.json").read_bytes())
            if process.returncode != expected or report["completed_steps"] != 10:
                raise AssertionError(report)
            for i, row in enumerate(report["steps"]):
                if (row["runner_error"] or row["metrics"]["functions"] != 2
                        or (row["delta"] is None) != (i == 0)):
                    raise AssertionError(row)
            return report

        good = replay("positive", 0)
        if (good["green_steps"] != 10 or good["regressions"] or
                sum(len(row["passed"]) for row in good["steps"]) != 112):
            raise AssertionError(good)
        # Overwrite existing stock while still passing the new atomic batch examples.
        source = REFERENCE.replace("balances.get(name, 0) + units", "units")
        (inputs / "10.py").write_text("STEP = 10\n" + source, encoding="utf-8")
        bad = replay("regression", 1)
        last = bad["steps"][-1]
        if bad["green_steps"] != 9 or "1.2" not in last["regressions"] or not last["new_feature_passed"]:
            raise AssertionError(last)
        print("Evolution: 10/10 rounds, 112/112 cases, execution guard and regression controls passed")


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
