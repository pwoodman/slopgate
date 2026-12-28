"""Recheck saved quality-trial production code against extra diagnostics. Trusted input only."""

import argparse
import json
from pathlib import Path

import bench
import quality_trial as trial
import route_boundaries
import webhook_extension


def evaluate(data):
    trial.audit(data)
    checks = {
        "webhooks": {"additional_unique_index": webhook_extension.CHECK},
        "retry_after": {
            name: "from scheduler import retry_after\nassert " + expr
            for name, expr in route_boundaries.CHECKS.items()
        },
        "intervals": {
            "isolated_empty": "from ranges import merge\nassert merge([(13,13)])==[]"
        },
        "inventory": {
            "rollback": "from stock import reserve\nx={'X':2,'Y':5}\nassert reserve(x, iter([('y',2),(' x ',2),('X',1)])) is False\nassert x=={'X':2,'Y':5}"
        },
    }
    out = {}
    for ticket, tests in checks.items():
        c = trial.study.HARD[ticket]
        code = next(
            row["saved"]["code"] for row in data["rows"] if row["ticket"] == ticket
        )
        out[ticket] = {}
        for name, body in tests.items():
            test = bench.suite(body)
            ref = bench.check(c, c.source.replace(c.bug, c.fix), test)
            if ref != "PASS":
                raise ValueError("reference failed " + name)
            out[ticket][name] = {
                "reference": ref,
                "submission": bench.check(c, code, test),
            }
    return out


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--report", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--binary", type=Path, default=bench.BINARY)
    args = p.parse_args()
    bench.BINARY = args.binary.resolve(strict=True)
    raw = args.report.read_bytes()
    result = evaluate(json.loads(raw))
    with args.out.open("x") as f:
        json.dump(
            {"report_sha256": trial.study.sha(raw), "checks": result}, f, indent=2
        )
    print(
        [
            (t, n, c["submission"])
            for t, tests in result.items()
            for n, c in tests.items()
            if c["submission"] != "PASS"
        ]
    )
