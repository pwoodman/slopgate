"""Check the retest ledger and independently grade all assigned files."""

import argparse
import json
import subprocess
import sys
from pathlib import Path

from audit_qwen import PUBLISHED, require
from humaneval_pilot import bench, sha

HERE = Path(__file__).resolve().parent
REPORTS = PUBLISHED / "retest"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--write", action="store_true", help="Create a new ledger once")
    parser.add_argument("--binary", type=Path, default=bench.BINARY)
    parser.add_argument(
        "--compact",
        action="store_true",
        help="Verify the compact candidate and fresh sample",
    )
    args = parser.parse_args()
    folder = PUBLISHED / "compact" if args.compact else REPORTS
    digest = sha(args.binary.read_bytes())
    ledger = folder / "ledger.json"
    files = {p.name: p.read_bytes() for p in folder.glob("*.json") if p != ledger}
    require(
        set(files)
        == {
            "automatic.json",
            "tree.json",
            "rust.json",
            "validation.json",
            "control.json",
            "holdout-control.json",
            "qwen-direct.json",
            "qwen-optional.json",
            "qwen-holdout-direct.json",
        }
        | ({"fresh-control.json", "qwen-fresh-direct.json"} if args.compact else set()),
        "unexpected reports",
    )
    data = {key: json.loads(raw) for key, raw in files.items()}
    rust = data.pop("rust.json")
    final = rust["final" if args.compact else "after_startup_check"]
    require(
        final["passed"] == (111 if args.compact else 110)
        and not final["failed"]
        and final["ignored"] == 0
        and not final["missing_pid"],
        "incomplete Rust tests",
    )
    require(all(r["binary_sha256"] == digest for r in data.values()), "binary mismatch")
    tree = data["tree.json"]
    require(
        tree["planned"] == 3 == len(tree["results"])
        and all(
            r["observed_alive"] == r["observed_stopped"] == 2 and r["status"] == "PASS"
            for r in tree["results"]
        ),
        "tree check incomplete",
    )
    validation = data["validation.json"]
    stages = [
        "self-test",
        "protocol",
        "install",
        "tree",
        "grader",
        "controls",
        "workflow",
        "profile",
    ]
    require(
        validation["planned"] == stages == [r["name"] for r in validation["results"]]
        and all(
            r["exit"] == 0 and r["status"] == "PASS" for r in validation["results"]
        ),
        "incomplete validation",
    )
    auto = data["automatic.json"]
    require(
        len(auto["profiles"]) == 9
        and all(r["status"] == "PASS" for r in auto["profiles"]),
        "client coverage",
    )
    require(
        len(auto["repairs"]) == 4
        and sum(r["mutants_killed"] for r in auto["repairs"]) == 9
        and all(r["tool_calls"] == 3 for r in auto["repairs"]),
        "repair controls",
    )
    cases = [[], ["--direct"], ["--direct", "--holdout"]]
    if args.compact:
        cases.append(["--direct", "--fresh"])
    for flags in cases:
        subprocess.run(
            [
                sys.executable,
                HERE / "audit_qwen.py",
                "--compact" if args.compact else "--retest",
                *flags,
            ],
            check=True,
        )
    summary = {
        "binary_sha256": digest,
        "artifacts": {k: sha(v) for k, v in sorted(files.items())},
    }
    if args.write:
        with ledger.open("x", encoding="utf8") as stream:
            json.dump(summary, stream, indent=2)
            stream.write("\n")
    else:
        require(json.loads(ledger.read_bytes()) == summary, "changed retest evidence")
    print("Retest checks passed", digest)


if __name__ == "__main__":
    main()
