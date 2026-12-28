"""Frozen assisted-only repair trial. --regrade executes trusted saved code."""

import argparse
import json
import os
import subprocess
import time
import urllib.request
from pathlib import Path

import bench
import route_trial as trial
from audit_repairs import require
from repair_results import valid_detections

study = trial.study
PLAN = [
    "inventory",
    "webhooks",
    "retry_after",
    "intervals",
    "signed_query",
    "pagination",
    "billing",
    "cache",
]


def inputs():
    files = trial.inputs()
    for f in [Path(__file__).resolve(), *sorted(study.PLUGIN.parent.glob("*.mjs"))]:
        files[f.relative_to(bench.ROOT).as_posix()] = study.sha(f.read_bytes())
    return files


def summarize(rows):
    result = study.summarize(rows).get("mcp", {})
    result["valid_detections"] = sum(valid_detections(r) for r in rows)
    result["strict_accepted"] = sum(
        study.passed(r, "strict") and r["accepted"] for r in rows
    )
    return result


def audit(data, regrade=False):
    require(
        data["stop"] == "complete"
        and data["plan"] == PLAN == [r["ticket"] for r in data["rows"]]
        and set(PLAN) == set(study.HARD),
        "missing or reordered ticket",
    )
    require(
        data["inputs"] == inputs()
        and data["binary_sha256"] == study.sha(bench.BINARY.read_bytes()),
        "input drift",
    )
    require(
        data["model"] == "local/" + study.MODEL and data["timeout"] == study.LIMIT,
        "wrong conditions",
    )
    require(
        set(data["controls"]) == set(PLAN)
        and all(c["quality_pass"] for c in data["controls"].values()),
        "calibration",
    )
    if regrade:
        require(data["controls"] == study.calibrate(), "calibration drift")
    for r in data["rows"]:
        c = study.HARD[r["ticket"]]
        require(
            r["arm"] == "mcp"
            and r["profile"] == "repair"
            and r["model"] == data["model"]
            and r["prompt_sha256"] == study.sha(study.prompt(c).encode()),
            "incorrect treatment",
        )
        require(
            (r["problem"] is None and r["exit"] == 0 and r["model_steps"] > 0)
            or (r["problem"] == "timeout" and r["elapsed_s"] >= study.LIMIT),
            "invalid completion",
        )
        require(
            r["tools"] == [[m["tool"], m["status"]] for m in r["measurements"]]
            and r["tool_output_bytes"]
            == sum(m["output_bytes"] for m in r["measurements"]),
            "tool trace mismatch",
        )
        used = any(
            tool.startswith("slopgate_") and status == "completed"
            for tool, status in r["tools"]
        )
        require(
            r["used"] == used and (not r["accepted"] or used), "incorrect attribution"
        )
        g = r["grade"]
        checks = g["checks"]
        scope = r["changed"] == sorted([c.module + ".py", bench.TEST])
        functional = checks["public"] == checks["hidden"] == "PASS"
        valid = (
            checks["candidate"] == checks["reference"] == "PASS"
            and checks["original"] == "FAIL"
        )
        require(
            g["killed"] == g["mutations"].count("FAIL")
            and len(g["mutations"]) == g["total"] == len(c.mutants),
            "fault count",
        )
        quality = functional and valid and g["killed"] == len(c.mutants)
        require(
            g["scope_pass"] == scope
            and g["functional"] == (scope and functional)
            and g["quality_pass"] == quality
            and g["strict"] == (scope and quality),
            "grade inflation",
        )
        if regrade:
            require(
                study.score(c, r["saved"]["code"], r["saved"]["tests"], r["changed"])
                == g,
                "grade drift " + r["ticket"],
            )
    require(data["summary"] == summarize(data["rows"]), "summary drift")


def save(path, data):
    tmp = path.with_suffix(path.suffix + ".tmp")
    with tmp.open("x", encoding="utf8") as f:
        json.dump(data, f, indent=2)
    os.replace(tmp, path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--binary", type=Path, default=bench.BINARY)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--live", action="store_true")
    mode.add_argument("--audit", action="store_true")
    mode.add_argument("--regrade", action="store_true")
    args = parser.parse_args()
    bench.BINARY = args.binary.resolve(strict=True)
    if not args.live:
        data = json.loads(args.report.read_bytes())
        audit(data, args.regrade)
        print(data["summary"])
        return
    if args.report.exists():
        parser.error("choose a new path")
    require(
        set(PLAN) == set(study.HARD) and len(PLAN) == len(study.HARD), "invalid plan"
    )
    started = time.monotonic()
    with urllib.request.urlopen(study.URL + "/models", timeout=8) as response:
        require(
            study.MODEL in [x["id"] for x in json.load(response)["data"]],
            "model unavailable",
        )
    exe = bench.opencode_exe()
    d = {
        "model": "local/" + study.MODEL,
        "timeout": study.LIMIT,
        "client": subprocess.check_output([exe, "--version"], text=True).strip(),
        "binary_sha256": study.sha(bench.BINARY.read_bytes()),
        "inputs": inputs(),
        "plan": PLAN,
        "controls": study.calibrate(),
        "stop": "in_progress",
        "rows": [],
    }
    save(args.report, d)
    for name in PLAN:
        require(
            inputs() == d["inputs"]
            and study.sha(bench.BINARY.read_bytes()) == d["binary_sha256"],
            "trial inputs changed",
        )
        row = trial.once(name, "mcp", exe)
        d["rows"].append(row)
        d.update(
            summary=summarize(d["rows"]), total_s=round(time.monotonic() - started, 2)
        )
        save(args.report, d)
        print(
            name,
            row["problem"],
            row["accepted"],
            row["grade"]["checks"],
            row["grade"]["killed"],
            row["elapsed_s"],
            flush=True,
        )
        require(row["problem"] in (None, "timeout"), "client error")
    d["stop"] = "complete"
    audit(d)
    save(args.report, d)


if __name__ == "__main__":
    main()
