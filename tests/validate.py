"""Run local SlopGate validation with a compact console summary and durable logs. No model calls."""

import argparse
from collections import Counter
import hashlib
import json
import os
import re
from pathlib import Path
import subprocess as sp
import sys
import time

from verify_evidence import verify_controls

ROOT = Path(__file__).resolve().parents[1]
BINARY = ROOT / "target/release" / ("slopgate.exe" if os.name == "nt" else "slopgate")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument(
        "--out",
        type=Path,
        required=True,
        help="new results directory, preferably inside target",
    )
    p.add_argument(
        "--quick",
        action="store_true",
        help="only the release self-test and bounded stdio checks",
    )
    p.add_argument(
        "--matrix",
        action="store_true",
        help="run all optional conformance workers, including browsers",
    )
    p.add_argument(
        "--services",
        action="store_true",
        help="start and tear down the disposable Windows SQL workers",
    )
    p.add_argument(
        "--scale", action="store_true", help="measure 10k latency and 100k parity"
    )
    p.add_argument(
        "--previous",
        type=Path,
        help="trusted frozen executable for three repeated fixed client trials",
    )
    p.add_argument(
        "--worker-python",
        type=Path,
        default=Path(sys.executable),
        help="interpreter with optional matrix dependencies",
    )
    opt = p.parse_args()
    if opt.quick and any([opt.matrix, opt.services, opt.scale, opt.previous]):
        p.error("remove --quick to include extended checks")
    if not BINARY.is_file():
        p.error("build the release first")
    out = opt.out.resolve()
    if out.exists():
        p.error("use a new output directory")
    worker = opt.worker_python.resolve(strict=True)
    if opt.previous:
        opt.previous = opt.previous.resolve(strict=True)
    if opt.services and os.name != "nt":
        p.error("the disposable service launcher requires Windows")
    env = {
        k: v
        for k, v in os.environ.items()
        if k not in ("SLOPGATE_COMPACT", "SLOPGATE_PROFILE", "SLOPGATE_TEXT_ONLY")
    }
    out.mkdir(parents=True)
    digest = hashlib.sha256(BINARY.read_bytes()).hexdigest()
    checks = [
        ("self-test", [BINARY, "--root", out, "--json", "self-test"]),
        (
            "protocol",
            [
                worker,
                "tests/matrix/run.py",
                "--area",
                "protocol",
                "--case",
                "protocol",
                "--case",
                "pagination",
                "--case",
                "logs",
                "--case",
                "freshness",
                "--case",
                "cancellation",
            ],
        ),
        ("exploration", [worker, "tests/exploration.py", BINARY]),
    ]
    if not opt.quick:
        checks.extend(
            [
                ("install", [sys.executable, "tests/installation.py"]),
                ("tree", [sys.executable, "tests/tree_timeout.py", "--repeat", "1"]),
                ("grader", [sys.executable, "tests/live/test_benchmark.py"]),
                ("controls", [sys.executable, "tests/live/bench.py"]),
                ("workflow", [sys.executable, "tests/live/workflow_controls.py"]),
                (
                    "profile",
                    [
                        sys.executable,
                        "tests/live/workflow_controls.py",
                        "--repair-profile",
                    ],
                ),
            ]
        )
    if opt.matrix:
        checks.append(("native", [worker, "tests/matrix/run.py"]))
    if opt.services:
        checks.append(("services", [worker, "tests/matrix/local_db.py"]))
    if opt.previous:
        checks.append(
            (
                "client",
                [
                    sys.executable,
                    "tests/live/protocol_cost.py",
                    "--previous",
                    opt.previous,
                    "--repeat",
                    "3",
                ],
            )
        )
    if opt.scale:
        checks.extend(
            [
                (n, [sys.executable, f"tests/{n}.py", "--binary", BINARY])
                for n in ["latency", "scale"]
            ]
        )
    rows = []
    summary = dict(
        binary_sha256=digest,
        planned=[n for n, _ in checks],
        results=rows,
        complete=False,
        status="UNVERIFIED",
    )

    def save():
        temp = out / "summary.tmp"
        temp.write_text(json.dumps(summary, indent=2) + "\n", encoding="utf8")
        temp.replace(out / "summary.json")

    save()
    for name, cmd in checks:
        start = time.monotonic()
        log = out / (name + ".log")
        artifact = out / (name + ".json")
        if name not in ("self-test", "install", "grader"):
            cmd = [*cmd, "--out", artifact]
        row = dict(name=name, status="FAIL")
        try:
            if hashlib.sha256(BINARY.read_bytes()).hexdigest() != digest:
                raise ValueError("release changed")
            with log.open("xb") as dst:
                child = sp.run(
                    cmd,
                    cwd=ROOT,
                    env=env,
                    stdin=sp.DEVNULL,
                    stdout=dst,
                    stderr=sp.STDOUT,
                )
            row["exit"] = child.returncode
            if child.returncode != 0 and not (
                child.returncode == 2 and name in ("native", "services", "protocol")
            ):
                raise ValueError("command failed")
            if name in ("self-test", "install"):
                data = json.loads(log.read_bytes())
                if data["status"] != "PASS":
                    raise ValueError("smoke status")
                artifact.write_text(json.dumps(data, indent=2) + "\n", encoding="utf8")
            if name != "grader":
                data = json.loads(artifact.read_bytes())
                if name != "self-test" and data["binary_sha256"] != digest:
                    raise ValueError("binary mismatch")
            if name == "grader":
                output = log.read_text(encoding="utf8")
                count = re.search(r"Ran (\d+) tests in", output)
                if (
                    not count
                    or int(count[1]) < 6
                    or not output.strip().endswith("\nOK")
                ):
                    raise ValueError("empty, skipped or incomplete grader tests")
            if name in ("controls", "profile", "workflow"):
                verify_controls(name, data, digest)
            if name == "exploration" and (
                data.get("status") != "PASS" or not data.get("complete")
                or {r.get("mode") for r in data.get("results", [])} != {"structured", "text-only"}
                or len(data["results"]) != 2
                or any(r.get("status") != "PASS" for r in data["results"])
            ):
                raise ValueError("incomplete exploration checks")
            if name == "tree" and (
                len(data["results"]) != 1 or data["results"][0]["status"] != "PASS"
            ):
                raise ValueError("incomplete timeout check")
            if name == "install" and not data["active_client_preserved"]:
                raise ValueError("client lifecycle check")
            if name in ("native", "services", "protocol"):
                entries = data["results"]
                if (
                    not data["complete"]
                    or not entries
                    or data["planned"] != len(entries)
                    or len({(r["area"], r["name"]) for r in entries}) != len(entries)
                    or (
                        name == "protocol"
                        and {r["name"] for r in entries}
                        != {
                            "protocol",
                            "pagination",
                            "logs",
                            "freshness",
                            "cancellation",
                        }
                    )
                ):
                    raise ValueError("partial matrix")
                counts = Counter(r["status"] for r in entries)
                if counts.keys() - {"PASS", "UNVERIFIED"} or bool(
                    counts["UNVERIFIED"]
                ) != (child.returncode == 2):
                    raise ValueError("matrix status mismatch")
                row["counts"] = dict(counts)
            if hashlib.sha256(BINARY.read_bytes()).hexdigest() != digest:
                raise ValueError("release changed during check")
            row["status"] = "PASS" if child.returncode == 0 else "UNVERIFIED"
        except (OSError, ValueError, KeyError, TypeError, IndexError) as exc:
            row["error"] = str(exc)[:120]
        row["seconds"] = round(time.monotonic() - start, 2)
        rows.append(row)
        save()
        print(
            name,
            row["status"],
            str(row["seconds"]) + "s",
            row.get("counts", row.get("error", "")),
            flush=True,
        )
    states = {r["status"] for r in rows}
    summary["complete"] = len(checks) == len(rows)
    summary["status"] = (
        "FAIL"
        if "FAIL" in states
        else "UNVERIFIED"
        if "UNVERIFIED" in states
        else "PASS"
    )
    save()
    print("Selected checks", summary["status"], out / "summary.json")
    return {"PASS": 0, "FAIL": 1, "UNVERIFIED": 2}[summary["status"]]


if __name__ == "__main__":
    raise SystemExit(main())
