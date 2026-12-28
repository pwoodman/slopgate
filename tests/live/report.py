"""Build a paired comparison. A missing arm or incomplete provider response is never a success."""

import argparse
from collections import Counter, defaultdict
import json
import random
import statistics
import math
from pathlib import Path


def summary(rows):
    def total(key):
        vals = [row["tokens"].get(key) if row.get("tokens") else None for row in rows]
        return sum(vals) if all(v is not None for v in vals) else None

    return {
        "runs": len(rows),
        "hidden_pass": sum(
            row.get("checks", {}).get("hidden") == "PASS" for row in rows
        ),
        "scope_pass": sum(row["scope_pass"] for row in rows),
        "red_on_starter": sum(
            row.get("checks", {}).get("original") == "FAIL" for row in rows
        ),
        "strict_pass": sum(row["status"] == "PASS" for row in rows),
        "mutants_caught": sum(row.get("killed", 0) for row in rows),
        "mutants_assessed": sum(row.get("total", 0) for row in rows),
        "elapsed_s": round(sum(row["elapsed_s"] for row in rows), 2),
        "steps": sum(row["model_steps"] for row in rows),
        "calls": sum(len(row["tools"]) for row in rows),
        "tool_errors": sum(
            state == "error" for row in rows for _, state in row["tools"]
        ),
        "tool_output_bytes": sum(row["tool_output_bytes"] for row in rows),
        "tokens": {
            key: total(key)
            for key in ("input", "output", "reasoning", "cache_read", "cache_write")
        },
    }


def metrics(row):
    tokens = row.get("tokens") or {}
    return dict(
        seconds=row.get("elapsed_s"),
        steps=row.get("model_steps"),
        calls=len(row.get("tools", [])),
        bytes=row.get("tool_output_bytes"),
        errors=sum(s == "error" for _, s in row.get("tools", [])),
        input=tokens.get("input"),
        output=tokens.get("output"),
        cache_read=tokens.get("cache_read"),
        reasoning=tokens.get("reasoning"),
        strict=int(row["status"] == "PASS"),
    )


def quantile(values, q):
    values = sorted(values)
    return values[max(0, math.ceil(len(values) * q) - 1)] if values else None


def paired_stats(rows, arm, reference):
    groups = defaultdict(list)
    for pair in rows:
        groups[pair[arm]["case"]].append((metrics(pair[arm]), metrics(pair[reference])))
    rng = random.Random(20261218)
    result = {}
    for metric in metrics({"status": "FAIL"}):
        clusters = []
        for trials in groups.values():
            if any(a[metric] is None or b[metric] is None for a, b in trials):
                break
            clusters.append([a[metric] - b[metric] for a, b in trials])
        if len(clusters) != len(groups) or not clusters:
            continue
        changes = [v for cluster in clusters for v in cluster]
        ci = None
        if len(clusters) > 1:
            estimates = []
            for _ in range(2000):
                draw = rng.choices(clusters, k=len(clusters))
                estimates.append(sum(map(sum, draw)) / sum(map(len, draw)))
            ci = [round(quantile(estimates, q), 3) for q in (0.025, 0.975)]
        result[metric] = dict(
            mean_difference=round(statistics.mean(changes), 3),
            median_difference=round(statistics.median(changes), 3),
            cluster_ci95=ci,
        )
    return result


def compare(report):
    grouped = defaultdict(dict)
    for row in report["results"]:
        if row["arm"] == "control":
            continue
        key = (row["case"], row["trial"])
        if row["arm"] in grouped[key]:
            raise ValueError(f"duplicate arm for {key}")
        grouped[key][row["arm"]] = row
    planned = set(report.get("planned_arms") or ("mcp", "plain"))
    if planned == {"control"}:
        return {"controls": len(report["results"]), "model_trials": 0}
    keys = set(grouped)
    if report.get("planned_cases"):
        keys.update(
            (case, trial)
            for case in report["planned_cases"]
            for trial in range(1, report["repeat"] + 1)
        )
    complete, excluded = [], []
    for key in sorted(keys):
        arms = grouped[key]
        if set(arms) != planned or any(
            r["status"] == "UNVERIFIED" for r in arms.values()
        ):
            excluded.append(key)
        elif len({r["model"] for r in arms.values()}) != 1:
            raise ValueError(f"mismatched models for {key}")
        elif report.get("automatic") and (
            len({r.get("prompt_sha256") for r in arms.values()}) != 1
            or not all(
                r.get("automatic") and r.get("prompt_sha256") for r in arms.values()
            )
        ):
            raise ValueError(f"mismatched untuned prompts for {key}")
        else:
            for name, row in arms.items():
                expected = report.get(
                    "previous_sha256" if name == "previous" else "binary_sha256"
                )
                if name != "plain" and row.get("binary_sha256", expected) != expected:
                    raise ValueError("mixed binary revisions")
            complete.append(arms)
    totals = {}
    attempted = {}
    for arm in sorted(planned):
        rows = [pair[arm] for pair in complete]
        all_rows = [arms[arm] for arms in grouped.values() if arm in arms]
        successes = sum(r["status"] == "PASS" for r in all_rows)

        def cost(metric):
            values = [metrics(r)[metric] for r in all_rows]
            if not successes or any(v is None for v in values):
                return None
            return round(sum(values) / successes, 3)

        attempted[arm] = dict(
            planned=len(keys),
            attempted=len(all_rows),
            elapsed_all_attempts_s=round(sum(r["elapsed_s"] for r in all_rows), 2)
            if all_rows and all(r.get("elapsed_s") is not None for r in all_rows)
            else None,
            errors_by_tool=dict(
                Counter(
                    tool
                    for r in all_rows
                    for tool, state in r.get("tools", [])
                    if state == "error"
                )
            ),
            gate_accepted_but_quality_failed=sum(
                r.get("mcp_accepted") is True and r.get("quality_pass") is False
                for r in all_rows
            ),
            problems=dict(Counter(r["problem"] for r in all_rows if r.get("problem"))),
            missing=len(keys) - len(all_rows),
            strict_success=successes,
            unverified=sum(r["status"] == "UNVERIFIED" for r in all_rows),
            cost_per_strict_success={
                key: cost(key)
                for key in ("seconds", "input", "output", "steps", "bytes")
            },
        )
        if not rows:
            continue
        seconds = [r["elapsed_s"] for r in rows]
        totals[arm] = {
            **summary(rows),
            "median_seconds": round(statistics.median(seconds), 3),
            "p95_seconds": quantile(seconds, 0.95),
        }
    differences = {}
    for candidate in ("mcp", "grouped"):
        if candidate not in planned:
            continue
        for other in ("previous", "plain"):
            if other in planned and complete:
                differences[candidate + "_minus_" + other] = paired_stats(
                    complete, candidate, other
                )
    return dict(
        complete_pairs=len(complete),
        excluded=excluded,
        totals=totals,
        intention_to_run=attempted,
        ticket_clusters=len({r[next(iter(r))]["case"] for r in complete}),
        paired=differences,
        note="Cluster bootstrap by ticket. A four-ticket study cannot establish release performance.",
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    args = parser.parse_args()
    print(
        json.dumps(
            compare(json.loads(args.report.read_text(encoding="utf8"))), indent=2
        )
    )
