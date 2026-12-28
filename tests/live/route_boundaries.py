"""Post-trial boundary diagnostics for trusted saved retry submissions."""

import argparse
import json
from pathlib import Path

import bench
from hard_cases import HARD
from repair_benchmark import sha

CHECKS = {
    "zero": "retry_after('0',7,12) == 0",
    "capped_default": "retry_after('invalid',9,5) == 5",
    "large_digits": "retry_after('9'*8000,3,99) == 99",
    "leading_zeroes": "retry_after('0'*8000+'2',3,99) == 2",
    "signed": "retry_after('+2',5,99) == 5",
    "non_ascii": r"retry_after('\u0663',5,99) == 5",
    "trim_tabs": r"retry_after('\t003 ',5,99) == 3",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--paired", type=Path, required=True)
    parser.add_argument("--repeat", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    c = HARD["retry_after"]
    data = json.loads(args.paired.read_bytes())
    variants = {"reference": c.source.replace(c.bug, c.fix), "original": c.source}
    variants.update(
        (r["arm"], r["saved"]["code"])
        for r in data["rows"]
        if r["ticket"] == "retry_after"
    )
    inputs = {"paired": sha(args.paired.read_bytes())}
    if args.repeat:
        r = json.loads(args.repeat.read_bytes())["row"]
        if r["ticket"] != "retry_after":
            raise ValueError("wrong repeat")
        variants["followup"] = r["saved"]["code"]
        inputs["followup"] = sha(args.repeat.read_bytes())
    results = {
        name: {
            k: bench.check(
                c, code, bench.suite("from scheduler import retry_after\nassert " + v)
            )
            for k, v in CHECKS.items()
        }
        for name, code in variants.items()
    }
    if (
        set(results["reference"].values()) != {"PASS"}
        or results["original"]["zero"] != "FAIL"
    ):
        raise ValueError("calibration failed")
    with args.out.open("x") as f:
        json.dump(
            {"inputs": inputs, "post_hoc": True, "checks": CHECKS, "results": results},
            f,
            indent=2,
        )
    for name, checks in results.items():
        print(name, {k: v for k, v in checks.items() if v != "PASS"})


if __name__ == "__main__":
    main()
