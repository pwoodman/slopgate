"""Check published benchmark denominators and report controls without a live provider."""

import hashlib
import json
import statistics
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BASE = ROOT / "docs/benchmarks"


def read(file):
    return json.loads((BASE / file).read_bytes())


def require(value, message):
    if not value:
        raise ValueError(message)


def main():
    ledger = read("implementation/ledger.json")
    ctx = read("pilot/context.json")
    corpus = read("implementation/corpus.json")
    data = read("pilot/free-attempt.json")
    controls = read("pilot/control.json")
    require(
        all(
            v["binary_sha256"] == ledger["binary_sha256"]
            for v in [ctx, corpus, data, controls]
        ),
        "inconsistent binary",
    )
    require(
        ctx["fixture_sha256"]
        == hashlib.sha256(
            (Path(__file__).parent / "context_cost.py").read_bytes()
        ).hexdigest(),
        "context harness changed",
    )
    require(
        ctx["dataset_sha256"] == corpus["sha256"]
        and ctx["known_locations"]
        and not ctx["model_calls"],
        "invalid reference context",
    )
    expected = {
        r["id"]: r.get("source_sha256") for r in corpus["reference_edit_controls"]
    }
    require(
        len(ctx["results"]) == ctx["planned"] == len(expected) == 216,
        "invalid denominator",
    )
    require(
        {r["id"]: r.get("source_sha256") for r in ctx["results"]} == expected,
        "missing case or source mismatch",
    )
    rows = [r for r in ctx["results"] if r["status"] in ("exact", "fallback")]
    require(
        len(rows) == 214
        and all(
            r["hunks"] >= 1
            and r["full"] > 0
            and r["raw_ranges"] > 0
            and r["targeted"] > 0
            and (r["status"] != "fallback" or r["targeted"] > r["full"])
            for r in rows
        ),
        "incorrect fallback",
    )
    summary = {
        k: sum(r[k] for r in rows) for k in ("full", "raw_ranges", "targeted", "hunks")
    }
    summary.update(
        files=len(rows),
        exact=sum(r["status"] == "exact" for r in rows),
        smaller=sum(r["targeted"] < r["full"] for r in rows),
    )
    require(summary == ctx["summary"] and summary["hunks"] == 435, "mismatched totals")
    plan = controls["plan"]
    require(
        len(plan) == 24
        and len({t for t, _ in plan}) == 12
        and all({a for k, a in plan if k == t} == {"mcp", "plain"} for t, _ in plan),
        "unpaired plan",
    )
    require(
        controls["controls"] == 12
        and not controls["live"]
        and not controls["rows"]
        and data["plan"] == plan,
        "invalid calibration",
    )
    require(
        data["live"]
        and data["stop"] == "provider_free_limit"
        and len(data["rows"]) == 1
        and data["rows"][0]["problem"] == data["stop"]
        and data["summary"]["completed_pairs"] == 0
        and data["summary"]["paired_delta_pp"] is None,
        "incomplete pilot presented as scored",
    )
    print(summary)
    print(
        "Aggregate reduction {:.1f}%, median per file {:.1f}%. Free-provider pairs 0.".format(
            100 * (1 - summary["targeted"] / summary["full"]),
            statistics.median(100 * (1 - r["targeted"] / r["full"]) for r in rows),
        )
    )


if __name__ == "__main__":
    main()
