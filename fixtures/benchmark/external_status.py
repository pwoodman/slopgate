"""Regrade the four saved SciCode model files. Gold stays inside the grader."""

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DIST = ROOT / "dist"
sys.path.insert(0, str(DIST))


def load_jsonl(path: Path):
    if not path.exists():
        return []
    rows = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.strip():
            rows.append(json.loads(line))
    return rows


def regrade_saved():
    try:
        from grade_scicode import grade
    except Exception as exc:
        return {"status": "UNVERIFIED", "reason": str(exc), "rows": []}
    dev = {
        str(row["problem_id"]): row
        for row in load_jsonl(DIST / "problems_dev.jsonl")
    }
    rows = []
    for problem_id in ("1", "3", "4", "6"):
        source = DIST / "scicode-r2" / problem_id / "solution.py"
        if problem_id not in dev or not source.exists():
            rows.append({"problem_id": problem_id, "status": "UNVERIFIED"})
            continue
        result = grade(dev[problem_id], source.read_text(encoding="utf-8"))
        rows.append(
            {
                "problem_id": problem_id,
                "status": result["status"],
                "passed": result["passed"],
                "failed": result["failed"],
            }
        )
    return {
        "note": "Saved model files. First sub-step of each problem.",
        "rows": rows,
        "problems_pass": sum(1 for row in rows if row.get("status") == "PASS"),
        "problems": len(rows),
        "tests_passed": sum(row.get("passed", 0) for row in rows),
        "tests_failed": sum(row.get("failed", 0) for row in rows),
    }


def main():
    report = {"scicode_saved_slice": regrade_saved()}
    DIST.mkdir(exist_ok=True)
    dest = DIST / "external-status.json"
    dest.write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(dest)


if __name__ == "__main__":
    main()
