"""Summarize every assigned attempt, retaining timeouts and separating file quality."""

import json
import math
from collections import Counter
from pathlib import Path
from statistics import median

BASE = Path(__file__).resolve().parents[2] / "docs/benchmarks/pilot"


def stats(rows):
    def count(k):
        if not all(k in (r["tokens"] or {}) for r in rows):
            return "unknown"
        return f"{sum(r['tokens'][k] for r in rows):,}"

    return [
        f"{sum(r['passed'] for r in rows)}/{len(rows)}",
        f"{sum(r['saved_code_passed'] for r in rows)}/{len(rows)}",
        sum(r["problem"] == "timeout" for r in rows),
        sum(r["used_mcp"] for r in rows),
        round(sum(r["elapsed_s"] for r in rows), 2),
        sum(r["model_steps"] for r in rows),
        sum(len(r["tools"]) for r in rows),
        sum(s == "error" for r in rows for _, s in r["tools"]),
        count("input"),
        count("cache_read"),
        count("output"),
    ]


def paired_costs(plain, assisted):
    if not plain or plain.keys() != assisted.keys():
        raise ValueError("mismatched tasks")
    seconds = [plain[k]["elapsed_s"] - assisted[k]["elapsed_s"] for k in plain]

    def reduction(read):
        left = [read(r) for r in plain.values()]
        right = [read(r) for r in assisted.values()]
        if None in left or None in right or sum(left) == 0:
            return None
        return round(100 * (sum(left) - sum(right)) / sum(left), 1)

    return {
        "seconds_pct": reduction(lambda r: r["elapsed_s"]),
        "input_pct": reduction(lambda r: (r["tokens"] or {}).get("input")),
        "output_pct": reduction(lambda r: (r["tokens"] or {}).get("output")),
        "steps_pct": reduction(lambda r: r["model_steps"]),
        "faster": sum(x > 0 for x in seconds),
        "tied": sum(x == 0 for x in seconds),
        "median_seconds_saved": round(median(seconds), 2),
    }


def describe(name, report):
    rows = report["rows"]
    groups = {
        a: {r["task"]: r for r in rows if r["arm"] == a} for a in ("plain", "mcp")
    }
    p, m = groups.values()
    if (
        set(p) != set(m)
        or len(p) != 12
        or len(rows) != 24
        or report["stop"] != "complete"
    ):
        raise ValueError("incomplete paired design")
    table = []
    for arm, items in groups.items():
        table.append(
            "| "
            + " | ".join(map(str, [name, arm, *stats(list(items.values()))]))
            + " |"
        )
    wins = [i for i in m if m[i]["passed"] and not p[i]["passed"]]
    losses = [i for i in m if p[i]["passed"] and not m[i]["passed"]]
    n = len(wins) + len(losses)
    prob = min(
        1,
        2 * sum(math.comb(n, i) for i in range(min(len(wins), len(losses)) + 1)) / 2**n,
    )
    print("\n".join(table))
    print(
        "Native and MCP reads in same attempt",
        sum(
            ["read", "completed"] in row["tools"]
            and ["sg_inspect", "completed"] in row["tools"]
            for row in m.values()
        ),
    )
    print("Paired reductions vs plain", paired_costs(p, m))
    print(
        "MCP wins",
        wins,
        "plain wins",
        losses,
        "paired delta",
        round((len(wins) - len(losses)) * 100 / 12, 2),
        "exact p",
        prob,
    )
    print(
        "Tool errors",
        Counter((r["arm"], t) for r in rows for t, s in r["tools"] if s == "error"),
    )
    print(
        "Incomplete",
        [
            (r["arm"], r["task"], r["problem"], r["saved_code_passed"])
            for r in rows
            if r["problem"]
        ],
    )
    print(
        "Wrong code",
        [(r["arm"], r["task"]) for r in rows if not r["saved_code_passed"]],
    )
    print(
        "Complete pairs",
        report["summary"]["completed_pairs"],
        "elapsed",
        report["elapsed_s"],
    )


if __name__ == "__main__":
    for folder in (BASE, BASE / "retest", BASE / "compact", BASE.parent / "repairs"):
        for name in ("optional", "direct", "holdout-direct", "fresh-direct"):
            file = folder / f"qwen-{name}.json"
            if file.exists():
                describe(f"{folder.name} {name}", json.loads(file.read_bytes()))
