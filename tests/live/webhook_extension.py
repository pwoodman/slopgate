"""Exploratory, post-trial schema change. Only run on trusted local submissions."""

import argparse
import json
from pathlib import Path

import audit_repairs as audit
import repair_benchmark as study

CHECK = """import sqlite3
from inbox import setup, receive
db = sqlite3.connect(':memory:')
setup(db)
db.execute('CREATE UNIQUE INDEX different_constraint ON inbox(body)')
assert receive(db, 'a', '1', 'payload') is True
assert receive(db, 'a', '1', 'changed') is False
with self.assertRaises(sqlite3.IntegrityError):
    receive(db, 'a', '2', 'payload')
assert db.execute('SELECT tenant, event, body FROM inbox').fetchall() == [('a','1','payload')]
db.close()
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report", type=Path, default=audit.FOLDER / "paired.json")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--routed", action="store_true")
    args = parser.parse_args()
    data = json.loads(args.report.read_bytes())
    audit.audit(data, routed=args.routed)
    case = study.HARD["webhooks"]
    test = study.bench.suite(CHECK)
    reference = case.source.replace(case.bug, case.fix)
    variants = {
        "reference": reference,
        "broad_ignore": reference.replace("ON CONFLICT(tenant,event)", "ON CONFLICT"),
    }
    variants.update(
        (row["arm"], row["saved"]["code"])
        for row in data["rows"]
        if row["ticket"] == "webhooks"
    )
    results = {k: study.bench.check(case, code, test) for k, code in variants.items()}
    if results["reference"] != "PASS" or results["broad_ignore"] != "FAIL":
        raise ValueError(results)
    with args.out.open("x", encoding="utf8") as f:
        json.dump(
            {
                "post_hoc": True,
                "test": CHECK,
                "results": results,
                "report_sha256": study.sha(args.report.read_bytes()),
            },
            f,
            indent=2,
        )
        f.write("\n")
    print(results)


if __name__ == "__main__":
    main()
