"""Exercise prior false passes and clean fixes with real MCP calls in fresh projects."""

import argparse
import json
import os
import tempfile
from pathlib import Path

import bench
import repair_benchmark as study

EXPECTED = {
    "webhooks": "broad_sqlite_conflict",
    "signed_query": "order_before_encoding",
    "retry_after": "fallback_limit",
}


def run(case, code, tests):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        bench.prepare(root, case)
        module = case.module + ".py"
        argv = bench.COMMAND.split()
        first = bench.call(
            root,
            "begin_task",
            goal=case.ticket,
            acceptance="tests pass",
            source=module,
            tests=bench.TEST,
            argv=argv,
        )
        scan = first["inspection"]
        red = bench.call(
            root,
            "patch_exact",
            path=bench.TEST,
            expected_hash=scan["related"][0]["expected_hash"],
            search=bench.EMPTY,
            replace=tests,
            argv=argv,
        )
        if red["status"] != "FAIL" or red["run"]["exit"] != 1:
            raise ValueError("expected failing original")
        try:
            result = bench.call(
                root,
                "patch_exact",
                path=module,
                expected_hash=scan["expected_hash"],
                search=case.source,
                replace=code,
                argv=argv,
                finish=True,
            )
        except RuntimeError as error:
            result = {"error": str(error)}
        receipt = root / ".slopgate/acceptance.json"
        return result, receipt.is_file() and json.loads(receipt.read_bytes()).get(
            "status"
        ) == "PASS"


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--binary", type=Path, default=bench.BINARY)
    p.add_argument(
        "--intervals",
        type=Path,
        help="Trusted paired report with the observed masked equality case",
    )
    args = p.parse_args()
    bench.BINARY = args.binary.resolve(strict=True)
    prior = bench.ROOT / "docs/benchmarks/repairs"
    data = (prior / "paired.json").read_bytes()
    if (
        study.sha(data)
        != json.loads((prior / "ledger.json").read_bytes())["artifacts"]["paired.json"]
    ):
        raise ValueError("historical input changed")
    os.environ["SLOPGATE_PROFILE"] = "repair"
    results = {}
    for row in json.loads(data)["rows"]:
        ticket = row["ticket"]
        if ticket not in EXPECTED or row["arm"] != "mcp":
            continue
        case = study.HARD[ticket]
        result, accepted = run(case, **row["saved"])
        if accepted or EXPECTED[ticket] not in json.dumps(result):
            raise ValueError((ticket, accepted, str(result)[-1300:]))
        clean, passed = run(
            case, case.source.replace(case.bug, case.fix), bench.suite(case.regression)
        )
        if not passed or clean.get("status") != "PASS":
            raise ValueError((ticket, "reference rejected", str(clean)[-1100:]))
        results[ticket] = {
            "prior_accepted": accepted,
            "reason": EXPECTED[ticket],
            "reference_accepted": passed,
        }
        print(ticket, results[ticket], flush=True)
    if results.keys() != EXPECTED.keys():
        raise ValueError("incomplete")
    if args.intervals:
        sample = json.loads(args.intervals.read_bytes())
        c = study.HARD["intervals"]
        row = next(
            r
            for r in sample["rows"]
            if r["ticket"] == "intervals" and r["arm"] == "mcp"
        )
        if row["grade"]["mutations"] != ["FAIL", "FAIL", "PASS"]:
            raise ValueError("expected third mutant to survive")
        saved = row["saved"]
        rejected, ok = run(c, **saved)
        if ok or "skipped_equal_pair" not in json.dumps(rejected):
            raise ValueError(str(rejected)[-900:])
        tests = saved["tests"].replace("[(2, 2), (1, 3)]), [(1, 3)]", "[(2, 2)]), []")
        if tests == saved["tests"]:
            raise ValueError("isolated fixture missing")
        grade = study.score(c, saved["code"], tests, row["changed"])
        clean, passed = run(c, saved["code"], tests)
        if not passed or not grade["strict"]:
            raise ValueError((grade, str(clean)[-800:]))
        results["intervals"] = {
            "prior_accepted": ok,
            "reason": "skipped_equal_pair",
            "corrected_accepted": passed,
            "corrected_grade": grade,
            "paired_sha256": study.sha(args.intervals.read_bytes()),
        }
    with args.out.open("x") as f:
        json.dump(
            {
                "binary_sha256": study.sha(bench.BINARY.read_bytes()),
                "prior_sha256": study.sha(data),
                "controls": results,
            },
            f,
            indent=2,
        )


if __name__ == "__main__":
    main()
