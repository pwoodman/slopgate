"""Run the release controls, then measure the same executable on alternating drives."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
import json
from pathlib import Path
import os
import re
import shutil
import subprocess as sp
import sys
import tempfile
import time

from latency import session
from staging_latency import measure

ROOT = Path(__file__).resolve().parents[1]
EXE = ROOT / "target/release" / ("slopgate.exe" if os.name == "nt" else "slopgate")
PY = sys.executable


def digest():
    return sha256(EXE.read_bytes()).hexdigest()


def save(file, data):
    with file.open("x", encoding="utf-8") as f:
        json.dump(data, f, indent=2)
        f.write("\n")


def suites(out, binary, jobs):
    records = {}
    for name, program in {
        "specialists": "specialists", "validation": "validate", "automation": "automation",
        "completion": "completion_controls", "automatic": "live/automatic", "project": "project_assistance",
        "replay": "replay_negatives", "behavior": "behavior", "cost": "assistance_cost", "assistance": "assistance"
    }.items():
        args = ["--out", out / "validate"] if name == "validation" else [
            "--binary", EXE, "--out", out / (name + ".json")]
        if name == "specialists":
            args.append("--all")
        records[name] = [PY, "tests/" + program + ".py", *args]
    plugins = dict(
        node=["node", "--test", "tests/compact_reads.mjs", "tests/retry_loop.mjs",
              "tests/opencode_v2.mjs", "tests/opencode_scoped.mjs"],
        scoped=[PY, "tests/test_scoped_repairs.py", EXE],
        rc2=[PY, "tests/test_rc2.py", "--binary", EXE],
        generalization=[PY, "tests/test_generalization.py", "--binary", EXE],
        recovery=[PY, "tests/test_mcp_recovery.py", "--binary", EXE],
        bridge=[PY, "tests/test_public_bridge.py"],
        suggestions=[PY, "tests/test_public_suggestions.py"],
    )
    records.update(plugins)

    def execute(key):
        start = time.monotonic()
        logfile = out / (key + ".log")
        with logfile.open("xb") as log:
            rc = sp.run(records[key], cwd=ROOT, stdout=log, stderr=sp.STDOUT).returncode
        if digest() != binary:
            raise RuntimeError("Release changed during checks")
        print(key, rc, round(time.monotonic() - start, 2), flush=True)
        return key, rc

    with ThreadPoolExecutor(jobs) as pool:
        result = dict(pool.map(execute, records))
    if any(result.values()):
        raise RuntimeError({k:v for k,v in result.items() if v})
    shutil.copyfile(out / "validate/summary.json", out / "validation.json")
    checks = {k:result[k] for k in plugins}
    log = (out / "node.log").read_text(encoding="utf-8")
    count = int(re.search(r"(?m)^(?:#|ℹ) pass (\d+)", log).group(1))
    save(out / "client.json", dict(binary_sha256=binary, exits=checks, node_passed=count))


def perf(out, binary, extended):
    clients = {}
    for name in ["OpenCode", "Codex"]:
        with tempfile.TemporaryDirectory() as tmp, session(EXE, Path(tmp), {}) as send:
            send("initialize", clientInfo={"name":name,"version":"2"},
                 protocolVersion="2025-11-25", capabilities={})
            page, size, _ = send("tools/list")
            tool, = [t for t in page["tools"] if t["name"] == "patch_exact"]
            clients[name] = dict(tools=len(page["tools"]), bytes=size,
                            patch_bytes=len(json.dumps(tool, separators=(",",":"), ensure_ascii=False).encode()))
    save(out / "discovery.json", dict(binary_sha256=binary, clients=clients))
    reports = {name: dict(binary_sha256=binary, drive=base.drive, results=[]) for name, base in
               [("staging", out), ("system-temp", Path(tempfile.gettempdir()))]}
    for size in (2, 100, 1000):
        order = list(reports) if size != 100 else list(reversed(reports))
        for key in order:
            base = out if key == "staging" else Path(tempfile.gettempdir())
            row = measure(EXE, base, size, 5)
            print(key, size, row["median"], flush=True)
            reports[key]["results"].append(row)
    for key, data in reports.items():
        save(out / (key + ".json"), data)
    for script, args in (("latency", ["--size","10000","--repeats","25"]),
                         ("scale", ["--size","300","--size","10000"] + (["--size","100000"] if extended else []))):
        sp.run([PY, "tests/" + script + ".py", "--binary", EXE, "--out", out / (script + ".json"),
                *args], cwd=ROOT, check=True)
    if digest() != binary:
        raise RuntimeError("Release changed during measurements")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--extended", action="store_true")
    parser.add_argument("--only", choices=("suites", "perf"))
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    binary = digest()
    if args.only != "perf":
        suites(out, binary, args.jobs)
    if args.only != "suites":
        perf(out, binary, args.extended)
