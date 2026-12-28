"""Audit two frozen studies and replay their stdio exchanges against a final release."""
import argparse
import csv
import hashlib
import html
import json
import tempfile
from pathlib import Path

from coordinated_cases import EXERCISES
from scoped_edit import parse_bundle
from trial import BIN, check, digest, load, save, session, write


def records(folder):
    end = load(folder/"end.json")
    check(end["submissions"] == digest(folder/"attempts.jsonl"), "submissions changed")
    rows = list(map(json.loads, (folder/"attempts.jsonl").read_bytes().splitlines()))
    check(len(rows) == len(end["grades"]), "missing grades")
    for row, grade in zip(rows, end["grades"]):
        check(all(row.get(k) == grade.get(k) for k in ("ex", "seed", "arm")), "grade order")
        if "source_sha256" in grade:
            check(hashlib.sha256(row["source"].encode()).hexdigest() == grade["source_sha256"], "wrong source")
    return rows, end


def replay(row, binary, old_binary):
    case = next(c for c in EXERCISES if c.name == row["ex"])
    path, caller = case.name + ".py", case.name + "_test.py"
    result = dict(ex=row["ex"], seed=row["seed"], arm=row["arm"], patches=0)
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        write(root, {path: case.source, caller: case.public})
        if row["probe"]:
            args = row["probe"]["arguments"].copy()
            args.pop("detail")
            with session(old_binary, root, timeout=60) as (call, _, __):
                original = call("probe", **args)
            result["before_bytes"] = len(json.dumps(original, ensure_ascii=False, separators=(",", ":")).encode())
        with session(binary, root, timeout=60) as (call, send, _):
            call("begin_task", title="Repair public behavior", scope=[path, caller], read=[path])
            if row["probe"]:
                report = call("probe", **row["probe"]["arguments"])
                result["after_bytes"] = len(json.dumps(report, ensure_ascii=False, separators=(",", ":")).encode())
                check(all(report[k] == row["evidence"][k] for k in ("cases", "candidates", "dependencies",
                                                                    "contracts")), "changed model evidence")
            for turn in row["turns"]:
                edits = parse_bundle(turn["response"]["choices"][0])
                if not edits:
                    check("patch" not in turn, "invalid bundle reached MCP")
                    continue
                first, *others = [dict(path=path, expected_hash=digest(root/path), symbol=k, replace=v)
                                  for k, v in edits]
                if others:
                    first["also"] = others
                reply = send("tools/call", dict(name="patch_exact", arguments=first))
                check(reply["isError"] == turn["patch"]["isError"], "guard result changed")
                if not reply["isError"]:
                    check((root/path).read_bytes() == turn["candidate"].encode(), "changed candidate")
                result["patches"] += 1
                if not turn["kept"]:
                    break
    return result


def block(label, data):
    if not isinstance(data, str):
        data = json.dumps(data, indent=2, ensure_ascii=False)
    return f"<details><summary>{html.escape(label)}</summary><pre>{html.escape(data)}</pre></details>"


def review(folder, before, after, audit, out):
    entries = []
    pieces = ['''<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>SlopGate repair review</title>
<style>body{max-width:1050px;margin:auto;padding:3vw;font:16px/1.45 system-ui;color:#183146;
background:#f2f6f7}details{background:white;padding:10px 15px;border:1px solid #d9e4e8;
border-radius:6px;margin:7px 0}summary{cursor:pointer;font-weight:600}pre{white-space:pre-wrap;
overflow-wrap:anywhere;font-size:14px}b{color:#007461}.fail{color:#b13e25}p{max-width:80ch}
td,th{padding:7px 16px;text-align:left;border-bottom:1px solid #cad8df}table{border-collapse:collapse}
</style><h1>SlopGate repair review</h1>
<p>Expand a run to inspect the server evidence, model input and reply, edit decision and independent grades.
The baseline saved selected probe fields. New runs include the complete structured probe result.
State traces come from the public test harness. Full grades include the reserved cases.</p>''']
    pieces.append("<table><tr><th>Mode</th><th>Full passes</th><th>Total tokens</th><th>Retries</th></tr>")
    for name, old in before["overall"].items():
        new = after["overall"][name]
        cells = [name, *(f"{a} → {b}" for a, b in [(old["passes"]["full"], new["passes"]["full"]),
                 (old["total_tokens"], new["total_tokens"]), (old["retries"], new["retries"])])]
        pieces.append("<tr>" + "".join(f"<td>{html.escape(v)}</td>" for v in cells) + "</tr>")
    pieces.append("</table>")
    for label, directory in [("New matched trials", "live"), ("Baseline", "baseline"),
                             ("Fresh transfer repairs", "transfer"), ("Frozen transfer replay", "replay"),
                             ("Guard follow-up · only two new replies", "guard-followup")]:
        if not (folder/directory/"end.json").exists():
            continue
        rows, end = records(folder/directory)
        pieces.append(f"<h2>{label}</h2>")
        for row, grade in zip(rows, end["grades"]):
            passed = grade["full_pass"] if "full_pass" in grade else grade["full"]["passed"]
            status = '<b>PASS</b>' if passed else '<b class="fail">FAIL</b>'
            turns = row.get("turns", [row])
            title = f"{row['ex']}  {row.get('arm', '')}  {row.get('seed', '')}"
            pieces.append(f"<details><summary>{status} &nbsp; {html.escape(title)} · {len(turns)} turn(s)</summary>")
            if row.get("probe"):
                pieces.append(block("Probe request and structured reply", row["probe"]))
            if row.get("evidence"):
                pieces.append(block("Selected evidence and public trace", row["evidence"]))
            for i, turn in enumerate(turns, 1):
                why = turn.get("reason", "initial" if i == 1 else "remaining_failure")
                if turn.get("replayed"):
                    why = "replayed " + why
                decision = turn.get("rejection") or ("retained" if turn["kept"] else "rejected")
                usage = turn.get("response", {}).get("usage", {})
                entries.append(dict(study=directory, exercise=row["ex"], arm=row.get("arm", "transfer"),
                                    seed=row.get("seed", 43), turn=i, reason=why, decision=decision,
                                    retained=turn["kept"], full_pass=passed,
                                    prompt_tokens=usage.get("prompt_tokens") if not turn.get("replayed") else 0,
                                    completion_tokens=usage.get("completion_tokens") if not turn.get("replayed") else 0))
                pieces.append(f"<h3>Turn {i} · {html.escape(why)} · {html.escape(decision)}</h3>")
                for k, name in [("probe", "MCP probe"), ("report", "MCP report"), ("request", "Model input"),
                                ("response", "Model reply"), ("patch", "MCP patch reply"),
                                ("before", "Previous cases"), ("after", "Candidate cases"),
                                ("public_log", "Public runner log")]:
                    if k in turn:
                        pieces.append(block(name, turn[k]))
            pieces.append(block("Retained source", row["source"]) + block("Independent grades", grade) + "</details>")
    pieces.append(block("Final release replay and structured byte counts", audit) + "</html>")
    (out/"review.html").write_text("\n".join(pieces), encoding="utf8")
    with (out/"turns.csv").open("w", newline="", encoding="utf8") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(entries[0]))
        writer.writeheader()
        writer.writerows(entries)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--binary", type=Path, default=BIN)
    args = parser.parse_args()
    folder, out = args.folder.resolve(), args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    old, new = [load(folder/f/"manifest.json") for f in ("baseline", "live")]
    for key in ("seeds", "model", "server", "group", "exercises", "arms", "temperature", "max_tokens",
                "max_retries", "prompt_ratio_target", "max_evidence_bytes"):
        check(old[key] == new[key], f"changed setting {key}")
    for name in ("coordinated_cases.py", "sandbox.py", "scoped_edit.py", "coordinated_feedback.py"):
        check(old["code"][name] == new["code"][name] == digest(Path(__file__).with_name(name)), name)
    check(old["binary"] == digest(folder/"before.exe"), "wrong baseline binary")
    previous, before = records(folder/"baseline")
    rows, after = records(folder/"live")
    key = lambda row: (row["ex"], row["seed"], row["arm"])
    old_by_key = {key(r): r for r in previous}
    check(len(old_by_key) == len(rows) and old_by_key.keys() == {key(r) for r in rows}, "unpaired runs")
    audit = [replay(r, args.binary.resolve(), folder/"before.exe") for r in rows]
    summary = dict(baseline=old["binary"], live=new["binary"], final=digest(args.binary),
                   same_initial_prompts=sum(old_by_key[key(r)]["turns"][0]["request"] == r["turns"][0]["request"]
                                            for r in rows), before=before["overall"], after=after["overall"],
                   replay=audit)
    save(out/"comparison.json", summary)
    review(folder, before, after, audit, out)
    print("Final release replayed", len(audit), "trials with matching evidence and edits")


if __name__ == "__main__":
    main()
