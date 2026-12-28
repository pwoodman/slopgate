"""Randomized paired trials on private local snapshots, with independent grading.

The operator supplies a trusted model driver and an isolated grader. Both read a
JSON object on stdin and return a JSON object on stdout. No shell is involved.
"""
import argparse
import itertools
import json
import math
import random
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

FEATURES = ("discovery", "compact_text", "caller_links", "strict_replay")


def schedule(manifest, seeds, order_seed):
    if len(set(seeds)) != len(seeds) or len(seeds) < 2:
        raise ValueError("Choose at least two distinct seeds")
    cases = manifest["cases"]
    if not cases or len({c["id"] for c in cases}) != len(cases):
        raise ValueError("Expected nonempty cases with distinct IDs")
    repositories = {c["repository"].strip().casefold() for c in cases}
    if "" in repositories or repositories.intersection(
        r.strip().casefold() for r in manifest["development_repositories"]
    ):
        raise ValueError("Use held-out repositories disjoint from development")
    rng = random.Random(order_seed)
    pairs = list(itertools.product(cases, seeds))
    rng.shuffle(pairs)
    for case, seed in pairs:
        arms = ["full", *FEATURES]
        rng.shuffle(arms)
        for arm in arms:
            yield case, seed, arm


def invoke(argv, payload, timeout):
    if not isinstance(argv, list) or not argv or not all(isinstance(a, str) for a in argv):
        raise ValueError("Driver and grader must be trusted argv arrays")
    run = subprocess.run(argv, input=json.dumps(payload), text=True, encoding="utf-8",
                         stdout=subprocess.PIPE, timeout=timeout, check=True)
    return json.loads(run.stdout)


def attempt(case, seed, arm, config, binary):
    enabled = {k: arm != k for k in FEATURES}
    start = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="sg-pair-") as folder:
        root = Path(folder).resolve()
        for path, content in case["files"].items():
            dest = (root / path).resolve()
            if not dest.is_relative_to(root) or ".slopgate" in dest.parts:
                raise ValueError("Non-project fixture path")
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(content, encoding="utf-8", newline="")
        payload = dict(root=str(root), prompt=case["prompt"], seed=seed,
                       server=[str(binary), "--root", str(root), "serve"],
                       env={"SLOPGATE_COMPACT": str(int(enabled["discovery"])),
                            "SLOPGATE_TEXT_ONLY": str(int(enabled["compact_text"])),
                            "SLOPGATE_CALLER_LINKS": str(int(enabled["caller_links"]))},
                       begin=dict(case["begin"], strict_repair=enabled["strict_replay"]))
        if not payload["begin"].get("required_suites"):
            raise ValueError("A fixed suite is required for paired replay")
        reply = invoke(config["driver"], payload, config["timeout_seconds"])
        billed = reply["billed_tokens"]
        if type(billed) is not int or billed < 0:
            raise ValueError("Missing measured billing data")
        grade = invoke(config["grader"], dict(root=str(root), case=case["id"]),
                       config["timeout_seconds"])
        if type(grade["passed"]) is not bool:
            raise ValueError("Grader did not return a boolean verdict")
    return dict(case=case["id"], repository=case["repository"], seed=seed,
                arm=arm, passed=grade["passed"], billed_tokens=billed,
                latency_s=time.monotonic() - start)


def summarize(rows):
    paired = {(r["case"], r["seed"]): r for r in rows if r["arm"] == "full"}
    report = {}
    for arm in ("full", *FEATURES):
        sample = [r for r in rows if r["arm"] == arm]
        if len(sample) != len(paired):
            raise ValueError("Incomplete paired trials")
        baseline = [paired[r["case"], r["seed"]] for r in sample]
        report[arm] = {"pairs": len(sample)}
        for metric in ("passed", "billed_tokens", "latency_s"):
            values = [r[metric] for r in sample]
            delta = [a - b[metric] for a, b in zip(values, baseline)]
            if not all(map(math.isfinite, values)):
                raise ValueError("Nonfinite measurement")
            report[arm][metric] = statistics.mean(values)
            report[arm][metric + "_delta_vs_full"] = statistics.mean(delta)
    return report


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("manifest", type=Path)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--seeds", nargs="+", type=int, default=[43, 89, 131])
    parser.add_argument("--order-seed", type=int, default=917)
    args = parser.parse_args()
    config = json.loads(args.manifest.read_text(encoding="utf-8"))
    jobs = list(schedule(config, args.seeds, args.order_seed))
    args.out.mkdir(parents=True, exist_ok=False)
    rows = []
    with (args.out / "trials.jsonl").open("x", encoding="utf-8") as out:
        for case, seed, arm in jobs:
            row = attempt(case, seed, arm, config, args.binary.resolve(strict=True))
            rows.append(row)
            print(json.dumps(row), file=out, flush=True)
    (args.out / "summary.json").write_text(json.dumps(summarize(rows), indent=2),
                                           encoding="utf-8")


if __name__ == "__main__":
    main()
