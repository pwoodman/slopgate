"""Try bounded order corrections on a rejected bundle, with no further model calls."""
import argparse
import io
import json
import tempfile
import tokenize
from pathlib import Path

from generalization import SCENARIOS, challenges, grade, test
from scoped_edit import evaluate, parse_bundle
from trial import BIN, Judge, check, digest, emit, load, save, session, write


def alternatives(edits):
    """Change one ordering operator in the reply. Preserve ties, literals and comments."""
    flip = {"<": ">", ">": "<", "<=": ">=", ">=": "<="}
    changes = []
    for index, (symbol, body) in enumerate(edits):
        for token in tokenize.generate_tokens(io.StringIO(body).readline):
            if token.type != tokenize.OP or token.string not in flip:
                continue
            line, col = token.start
            lines = body.splitlines(keepends=True)
            original = lines[line - 1]
            op = flip[token.string]
            lines[line - 1] = original[:col] + op + original[token.end[1]:]
            changed = edits.copy()
            changed[index] = symbol, "".join(lines)
            changes.append((dict(symbol=symbol, line=line, old=token.string, new=op), changed))
            if len(changes) > 3:
                return []  # Avoid selecting one answer from an incomplete search.
    return changes


def recover(judge, case, row, binary):
    last = row["turns"][-1]
    after = last.get("after")
    if last["kept"] or not after or last["before"] != row["after"]:
        return
    # Require evidence of both a genuine improvement and a new assertion failure.
    changes = {(last["before"][k], v) for k, v in after.items()}
    if ("ok", "FAIL") not in changes or ("FAIL", "ok") not in changes or "ERROR" in after.values():
        return
    edits = parse_bundle(last["response"]["choices"][0])
    options = alternatives(edits)
    if not options:
        return
    public, count = challenges(case)
    before = test(judge, case, row["source"], public, count)["outcomes"]
    check(all(before[k] == v for k, v in row["after"].items()), "public outcomes changed")
    trials = []
    path, caller = case.name + ".py", case.name + "_test.py"
    for change, bundle in options:
        with tempfile.TemporaryDirectory() as temp, session(binary, Path(temp), timeout=90) as (call, send, _):
            root = Path(temp)
            write(root, {path: row["source"], caller: public})
            call("begin_task", title="Check comparison direction", scope=[path, caller])
            sha = digest(root/path)
            check(sha == last["probe"]["result"]["expected_hash"], "stale candidate")
            decision = evaluate(judge, case.name, row["source"], public.encode(), before,
                                count, root, send, path, sha, bundle)
        complete = decision["kept"] and set(decision["after"].values()) == {"ok"}
        stable = complete and test(judge, case, decision["source"], public, count)["outcomes"] == decision["after"]
        trials.append(dict(change=change, before=before, reproduced=stable, decision=decision))
    row["order_trials"] = trials
    good = [t for t in trials if t["reproduced"]]
    if len(good) == 1:
        winner = good[0]
        decision = winner["decision"]
        row.update(source=decision["source"], kept=True, rejection=None, order_fix=winner["change"],
                   after={k: decision["after"][k] for k in row["after"]}, exploration_after=decision["after"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("parent", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--binary", type=Path, default=BIN)
    args = parser.parse_args()
    parent, out = args.parent, args.out
    config = load(parent/"manifest.json")
    path = parent/"attempts.jsonl"
    check(digest(path) == load(parent/"freeze.json")["submissions"], "changed submissions")
    check(config["binaries"]["after"] == digest(args.binary), "changed executable")
    for name, sha in config["code"].items():
        file = Path(__file__).with_name(name)
        if name == "behavior_cases.py":
            file = Path(__file__).resolve().parents[3]/"install"/name
        elif name == "automation.py":
            file = Path(__file__).resolve().parents[2]/name
        check(digest(file) == sha, f"changed {name}")
    cases = {c.name: c for c in SCENARIOS}
    judge = Judge()
    out.mkdir(exist_ok=False)
    save(out/"manifest.json", dict(config, parent=digest(path), replay=digest(Path(__file__))))
    for row in map(json.loads, path.read_bytes().splitlines()):
        for turn in row["turns"]:
            turn["replayed"] = True
        if row["arm"] == "after":
            recover(judge, cases[row["ex"]], row, args.binary)
        print(row["ex"], row["arm"], row.get("order_fix"), flush=True)
        row.pop("utc", None)
        emit(out/"attempts.jsonl", row)
    grade(out, judge)


if __name__ == "__main__":
    main()
