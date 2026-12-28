"""Export anonymous trial metrics without model text, candidate code, or log paths."""

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
from report import compare


def export(source):
    raw = source.read_bytes()
    original = json.loads(raw)
    if "planned_arms" not in original or "control" in original["planned_arms"]:
        raise ValueError("expected a live report")
    snapshot = source.parent
    for filename, key in [("slopgate.exe", "binary_sha256")]:
        if (
            hashlib.sha256((snapshot / filename).read_bytes()).hexdigest()
            != original[key]
        ):
            raise ValueError("binary digest mismatch")
    harness = (snapshot / "bench.py").read_bytes() + (
        snapshot / "cases.py"
    ).read_bytes()
    if hashlib.sha256(harness).hexdigest() != original["grader_sha256"]:
        raise ValueError("grader snapshot digest mismatch")
    data = {
        key: original[key]
        for key in (
            "planned_arms",
            "planned_cases",
            "repeat",
            "binary_sha256",
            "grader_sha256",
            "previous_sha256",
            "seed",
            "python",
            "opencode_version",
            "workflow_prompt",
            "repair_profile",
        )
        if key in original
    }
    data.update(source_sha256=hashlib.sha256(raw).hexdigest(), results=[])
    for row in original["results"]:
        trial = {
            k: row[k]
            for k in (
                "case",
                "arm",
                "model",
                "trial",
                "status",
                "exit",
                "problem",
                "prompt_sha256",
                "binary_sha256",
                "elapsed_s",
                "model_steps",
                "tokens",
                "tool_output_bytes",
                "tools",
                "checks",
                "mutations",
                "killed",
                "total",
                "scope_pass",
                "mcp_accepted",
                "quality_pass",
            )
            if k in row
        }
        if trial.get("problem") not in (
            None,
            "provider_free_limit",
            "timeout",
            "provider_or_cli_error",
            "incomplete_cli_run",
        ):
            trial["problem"] = "harness_error"
        trial["diff_sha256"] = (
            hashlib.sha256(row["diff"].encode()).hexdigest()
            if row.get("diff")
            else None
        )
        data["results"].append(trial)
    data["comparison"] = compare(data)
    for name, stats in data["comparison"]["intention_to_run"].items():
        attempts = [r for r in data["results"] if r["arm"] == name]
        stats["elapsed_all_attempts_s"] = (
            round(sum(r["elapsed_s"] for r in attempts), 2)
            if all("elapsed_s" in r for r in attempts)
            else None
        )
        stats["errors_by_tool"] = dict(
            Counter(k for r in attempts for k, s in r.get("tools", []) if s == "error")
        )
        stats["gate_accepted_but_quality_failed"] = sum(
            r.get("mcp_accepted") and not r.get("quality_pass", False) or False
            for r in attempts
        )
        stats["problems"] = dict(
            Counter(r["problem"] for r in attempts if r.get("problem"))
        )
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.out.exists():
        parser.error("choose a new file")
    data = export(args.source)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(data, indent=2) + "\n", encoding="utf8")
    print(data["comparison"]["intention_to_run"])
