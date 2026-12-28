"""Regrade paired NIM runs in WASI, checking pairing and exporting only metrics."""

import argparse
import json
from collections import Counter
from hashlib import sha256
from pathlib import Path
from statistics import median

import exploration_trial as exploration
import nvidia_scoped_holdout as scoped
import nvidia_trial as interactions


def load(path):
    return json.loads(path.read_bytes())


def require(condition, message):
    if not condition:
        raise ValueError(message)


def replay(folder, case, row):
    trace = load(folder / f"{case['id']}-{row['arm']}.json")
    require(trace["result"] == row, "trace does not match result")
    source = case["source"] + exploration.PADDING
    require(
        sha256(source.encode()).hexdigest() == row["source_sha256"], "changed starter"
    )
    for entry in trace["trace"]:
        name = entry.get("tool")
        if name not in ("edit_file", "patch_exact"):
            continue
        result = entry["result"]
        if name == "edit_file" and result != "Edit applied.":
            continue
        if name == "patch_exact" and "after_hash" not in result:
            if "FAIL" in result or result.startswith("Tool error:"):
                continue
            raise ValueError("unrecognized patch result")
        args = entry["arguments"]
        require(
            args["path"] == case["module"] + ".py"
            and source.count(args["search"]) == 1,
            "invalid recorded edit",
        )
        source = source.replace(args["search"], args["replace"], 1)
        source = source.replace("\r\n", "\n").replace("\r", "\n")
    require(
        (source != case["source"] + exploration.PADDING) == row["changed"],
        "wrong change flag",
    )
    require(
        source.endswith(exploration.PADDING) == row["padding_unchanged"],
        "padding mismatch",
    )
    return source


def summarize(rows):
    return {
        "passes": sum(r["status"] == "PASS" for r in rows),
        "attempts": len(rows),
        "public_pass": sum(r["public"] for r in rows),
        "reserved_pass": sum(r["reserved"] for r in rows),
        "unchanged": sum(not r["changed"] for r in rows),
        "median_seconds": round(median(r["seconds"] for r in rows), 3),
        "sum_seconds": round(sum(r["seconds"] for r in rows), 3),
        "turns": sum(r["turns"] for r in rows),
        "input_tokens": sum(r["input_tokens"] for r in rows),
        "cached_input_tokens": sum(r["cached_input_tokens"] for r in rows),
        "output_tokens": sum(r["output_tokens"] for r in rows),
        "tool_calls": dict(Counter(name for r in rows for name in r["tools"])),
        "automatic_calls": dict(Counter(name for r in rows for name in r["automatic"])),
        "prefill_bytes": sum(r.get("prefill_bytes", 0) for r in rows),
        "repeated_reads": (sum(r["repeated_reads"] for r in rows)
                           if all(r.get("repeated_reads") is not None for r in rows) else None),
    }


def audit(folder, mode):
    data = load(folder / "results.json")
    arms = ["native", "mcp"]
    direct = mode in ("known", "navigation", "outline")
    state = mode == "interactions"
    require(
        data["binary_sha256"] == sha256(exploration.BINARY.read_bytes()).hexdigest(),
        "wrong build",
    )
    require(data["model"] == interactions.MODEL, "wrong requested model")
    if direct:
        require(data.get("context", "outline") == mode, "wrong experiment")
    if not direct:
        require(
            data["plugin_sha256"]
            == scoped.digest(scoped.ROOT / "install/opencode-v2/scoped.js"),
            "changed plugin",
        )
    cal = load(folder / "calibration.json") if state else data["calibration"]
    require(cal["tool_call_correct"], "failed calibration")
    cases = {case["id"]: case for case in exploration.cases()}
    exercises = {case.name: case for case in scoped.EXERCISES}
    expected = (
        set(cases)
        if direct
        else (
            {
                case["id"]
                for case in cases.values()
                if case.get("index") in interactions.CASES
            }
            if state
            else set(exercises)
        )
    )
    require(
        len(expected) == data["planned_pairs"]
        and len(data["results"]) == 2 * len(expected),
        "partial experiment",
    )
    require(state or data["complete"], "collection incomplete")
    if not state:
        require(
            {p["case"] for p in data["preflight"]} == expected, "preflight coverage"
        )
        for p in data["preflight"]:
            require(
                p["starter_rejected"] and p["reference_passed"]
                if direct
                else p["pass"],
                "fixture preflight failed",
            )
    judge = interactions.CachedJudge()
    pairs = {}
    initial = {}
    for row in data["results"]:
        name = row["case" if direct else "name"]
        arm = row["arm"]
        require(
            name in expected and arm in arms and arm not in pairs.setdefault(name, {}),
            "unknown or repeated attempt",
        )
        require(row["status"] in ("PASS", "FAIL"), "unscored attempt")
        case = cases[name]
        auto = []
        if direct:
            identity = [row["prompt_sha256"], row["source_sha256"]]
            source = replay(folder, case, row)
            grade = exploration.grade(judge, case, source)
            details = grade["details"]
            original = row["grade"]["details"]
            stable = row["padding_unchanged"] and row["other_files_unchanged"]
            tools = [c["name"] for c in row["calls"]]
            usage = row["usage"]
            tokens = sum(t["prompt_tokens"] for t in usage)
            cached = sum(
                (t.get("prompt_tokens_details") or {}).get("cached_tokens", 0)
                for t in usage
            )
            output = sum(t["completion_tokens"] for t in usage)
            if arm == "mcp":
                if mode == "navigation":
                    auto = [c["name"] for c in row["automatic_calls"]]
                    require(
                        {"repo_map", "probe"} <= set(auto),
                        "missing navigation evidence",
                    )
                elif mode == "outline":
                    auto = ["inspect"]
                else:
                    require(not row.get("automatic_calls") and row["exploration_bytes"] == 0,
                            "unexpected automatic context")
        else:
            path = folder / f"{row['pair'] if state else name}-{arm}"
            identity = load(path / "input.json")
            source = (path / "result.txt").read_text(encoding="utf-8")
            require(
                (source != identity["files"]["limits.py"]) == row["changed"],
                "wrong change flag",
            )
            require(
                not row["rc"]
                and not row["errors"]
                and row["cost"] == 0
                and bool(row["connected"]) == (arm == "mcp"),
                "invalid client attempt",
            )
            grade = (
                interactions.evaluate(judge, case["index"], source)
                if state
                else scoped.grade(judge, exercises[name], source)
            )
            details = grade["checks"]
            original = row["grade"]["checks"]
            stable = row["stable"]
            events = [
                json.loads(line)
                for line in (path / "events.jsonl").read_bytes().splitlines()
                if line.startswith(b"{")
            ]
            usage = [
                e["part"]["tokens"] for e in events if e.get("type") == "step_finish"
            ]
            tools = [e["part"]["tool"] for e in events if e.get("type") == "tool_use"]
            require(
                tools == row["calls"] and len(usage) == row["turns"],
                "client event mismatch",
            )
            cached = sum(t["cache"]["read"] for t in usage)
            tokens = sum(t["input"] for t in usage) + cached
            output = sum(t["output"] for t in usage)
            require(output == row["output_tokens"], "client usage mismatch")
        require(initial.setdefault(name, identity) == identity, "mismatched inputs")
        require(usage and len(details) == len(original) == 2, "missing evidence")
        for check, saved in zip(details, original):
            require(
                (check["green"], check["count"]) == (saved["green"], saved["count"]),
                "replay test result differs",
            )
        passed = stable and row["changed"] and grade["narrow"] and grade["passed"]
        require(passed == (row["status"] == "PASS"), f"mismatch on {name} {arm}")
        pairs[name][arm] = {
            "status": row["status"],
            "seconds": row["seconds"],
            "changed": row["changed"],
            "stable": stable,
            "narrow": grade["narrow"],
            "public": details[0]["green"],
            "reserved": details[1]["green"],
            "test_counts": [c["count"] for c in details],
            "tools": tools,
            "automatic": auto,
            "input_tokens": tokens,
            "output_tokens": output,
            "cached_input_tokens": cached,
            "turns": len(usage),
            "finish": row.get("finish"),
            "prefill_bytes": row.get("exploration_bytes", 0),
            "repeated_reads": row.get("repeated_reads"),
            "source_sha256": sha256(source.encode()).hexdigest(),
        }
        print(mode, name, arm, row["status"], "confirmed", flush=True)
    require(
        set(pairs) == expected and all(set(p) == set(arms) for p in pairs.values()),
        "missing pairs",
    )
    return {
        "suite": mode,
        "requested_model": data["model"],
        "calibration_model": cal["returned_model"],
        "binary_sha256": data["binary_sha256"],
        "raw_sha256": sha256((folder / "results.json").read_bytes()).hexdigest(),
        "summary": {a: summarize([p[a] for p in pairs.values()]) for a in arms},
        "outcomes": dict(
            Counter("/".join(p[a]["status"] for a in arms) for p in pairs.values())
        ),
        "cases": pairs,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "suite", choices=["known", "outline", "navigation", "interactions", "scoped"]
    )
    parser.add_argument("folder", type=Path)
    parser.add_argument("--out", required=True, type=Path)
    opt = parser.parse_args()
    report = audit(opt.folder, opt.suite)
    with opt.out.open("x", encoding="utf-8") as f:
        json.dump(report, f, indent=2)
        f.write("\n")
