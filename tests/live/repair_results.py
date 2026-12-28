"""Descriptive results derived from paired attempts. Never run submitted code."""

import json
from pathlib import Path

import audit_repairs as audit
import repair_benchmark as study


def valid_detections(row):
    g = row["grade"]
    c = g["checks"]
    if c["candidate"] == c["reference"] == "PASS" and c["original"] == "FAIL":
        return g["killed"]
    return 0


def results(data, routed=False):
    audit.audit(data, routed=routed)
    rows = data["rows"]
    both = {r["ticket"] for r in rows if study.passed(r, "strict")}
    both -= {r["ticket"] for r in rows if not study.passed(r, "strict")}
    out = {"both_strict": sorted(both)}
    for arm in ("plain", "mcp"):
        selected = [r for r in rows if r["arm"] == arm]
        out[arm] = {
            "functional_artifacts": sum(r["grade"]["functional"] for r in selected),
            "strict_artifacts": sum(r["grade"]["strict"] for r in selected),
            "valid_detections": sum(map(valid_detections, selected)),
            "strict_excluding_billing": sum(
                study.passed(r, "strict") for r in selected if r["ticket"] != "billing"
            ),
            "both_strict_costs": study.summarize(
                [r for r in selected if r["ticket"] in both]
            ).get(arm),
            "leave_one_out": {
                skip["ticket"]: study.summarize(
                    [r for r in selected if r["ticket"] != skip["ticket"]]
                )[arm]
                for skip in selected
            },
        }
    return out


if __name__ == "__main__":
    import argparse

    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--report", type=Path, default=audit.FOLDER / "paired.json")
    p.add_argument("--out", type=Path)
    p.add_argument("--routed", action="store_true")
    args = p.parse_args()
    result = results(json.loads(args.report.read_bytes()), routed=args.routed)
    if args.out:
        with args.out.open("x", encoding="utf8") as f:
            json.dump(result, f, indent=2)
            f.write("\n")
    else:
        print(json.dumps(result, indent=2))
