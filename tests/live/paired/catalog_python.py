"""Paired free-hosted Python coding tasks; reserved grading runs only in WASI.

No generated source is executed on the host. The client receives only the
starter prompt; the held-out test code stays outside the workspace. Use --live
to call the named free endpoint after the reference and stub preflight.
"""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "install"))
import opencode
from sandbox import Judge

MODEL = "kilo-free/upstage/solar-mini-4-5-free"
PROVIDER = {"kilo-free": {"name": "Kilo Free", "npm": "@ai-sdk/openai-compatible",
    "options": {"baseURL": "https://ai-gateway.kilo.ai/api/v1", "apiKey": "anonymous"},
    "models": {"upstage/solar-mini-4-5-free": {"name": "Solar Mini Free", "tool_call": True,
               "limit": {"context": 6144, "output": 768}}}}}


def provider_retries(events):
    """Keep retry evidence even when OpenCode never emits a final error event."""
    result = []
    for event in events:
        if event.get("type") != "retry":
            continue
        error = event.get("error") or {}
        if not isinstance(error, dict):
            error = {}
        result.append({"type": str(error.get("type", "unknown"))[:100],
                       "status": error.get("status"),
                       "retry_after_ms": error.get("retryAfterMs"),
                       "attempt": event.get("attempt")})
    return result


def test_code(row):
    name = row["id"].split("_", 2)[2]
    tests, count = re.subn(r"\ncheck\([A-Za-z_]\w*\)\s*$", "", row["tests"])
    if count != 1:
        raise ValueError("unexpected test wrapper")
    return ("import unittest\nfrom solution import *\n" + tests +
            f"\nclass Evaluation(unittest.TestCase):\n    def test_problem(self):\n        check({name})\n").encode()


def collect(row, arm, out, binary, cli):
    folder = out / f"{row['id']}-{arm}"
    folder.mkdir()
    with tempfile.TemporaryDirectory(prefix="sg-catalog-") as tmp:
        root = Path(tmp) / "work"
        profile = Path(tmp) / "profile"
        root.mkdir()
        profile.mkdir()
        source = root / "solution.py"
        source.write_text(row["prompt"], encoding="utf8", newline="\n")
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("OPENCODE_", "SLOPGATE_"))
               and not any(s in k.upper() for s in ("TOKEN", "SECRET", "API_KEY", "PASSWORD"))}
        env.update(HOME=str(profile), USERPROFILE=str(profile), OPENCODE_DISABLE_AUTOUPDATE="true",
                   OPENCODE_DISABLE_PROJECT_CONFIG="true", OPENCODE_DISABLE_MODELS_FETCH="true",
                   **{"XDG_" + k + "_HOME": str(profile / k) for k in ("CACHE", "CONFIG", "DATA", "STATE")})
        cfg = {"model": MODEL, "small_model": MODEL, "provider": PROVIDER, "plugins": [],
               "compaction": {"auto": False}}
        if arm == "mcp":
            opencode.register(cfg, binary, root, "general", v2=True)
        cfg["plugins"].append((Path(__file__).parent / "catalog_guard").as_posix())
        env["OPENCODE_CONFIG_CONTENT"] = json.dumps(cfg)
        prompt = ("Complete the function in solution.py according to its docstring. "
                  "Use available file tools to save your solution in solution.py. "
                  "Do not run commands. Keep the existing function signature.")
        command = [str(cli), "run", "--standalone", "--agent", "build", "--format", "json",
                   "--archived", "--title", "Coding benchmark", "--model", MODEL,
                   "--print-logs", prompt]
        start = time.monotonic()
        try:
            proc = subprocess.run(command, cwd=root, env=env, capture_output=True, timeout=75)
            rc, stdout, stderr = proc.returncode, proc.stdout, proc.stderr
        except subprocess.TimeoutExpired as exc:
            rc, stdout, stderr = 124, exc.stdout or b"", exc.stderr or b""
        (folder / "events.jsonl").write_bytes(stdout)
        (folder / "stderr.log").write_bytes(stderr)
        text = source.read_text(encoding="utf8")
        (folder / "candidate.py.txt").write_text(text, encoding="utf8")
        events = [json.loads(line) for line in stdout.splitlines() if line.startswith(b"{")]
        steps = [e["part"] for e in events if e.get("type") == "step_finish"]
        errors = [e.get("error", {}).get("type", "error") for e in events if e.get("type") == "error"]
        record = {"id": row["id"], "arm": arm, "model": MODEL, "rc": rc, "errors": errors,
                  "steps": len(steps), "cost": sum(float(s.get("cost", 0)) for s in steps),
                  "seconds": round(time.monotonic() - start, 2), "changed": text != row["prompt"],
                  "calls": [e["part"]["tool"] for e in events if e.get("type") == "tool_use"],
                  "provider_retries": provider_retries(events),
                  "connected": bool(re.search(rb'mcp connected" server=slopgate tools=[1-9]', stderr))}
        (folder / "attempt.json").write_text(json.dumps(record, indent=2) + "\n")
        print(json.dumps(record), flush=True)
        return record, text


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--catalog", type=Path, required=True)
    p.add_argument("--references", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--binary", type=Path, default=ROOT / "target/release/slopgate.exe")
    p.add_argument("--live", action="store_true")
    args = p.parse_args()
    if args.out.exists():
        p.error("use a fresh output directory")
    catalog_raw = args.catalog.read_bytes()
    catalog = json.loads(catalog_raw)
    rows = [r for r in catalog["rows"] if r["language"] == "python"]
    reference_raw = args.references.read_bytes()
    if hashlib.sha256(reference_raw).hexdigest() != catalog["files_sha256"]["python"]:
        p.error("reference dataset hash does not match the catalog")
    refs = {int(r["task_id"].split("/")[1]): r for line in gzip.decompress(reference_raw).splitlines()
            if (r := json.loads(line))}
    if any(refs[int(row["id"].split("_")[1])]["prompt"] != row["prompt"] for row in rows):
        p.error("catalog and reference prompts do not match")
    args.out.mkdir(parents=True)
    judge = Judge()
    controls = []
    for row in rows:
        ref = refs[int(row["id"].split("_")[1])]
        expected = judge.test("solution", ref["prompt"] + ref["canonical_solution"], test_code(row), details=True)
        stub = judge.test("solution", row["prompt"], test_code(row), details=True)
        controls.append({"id": row["id"], "reference": expected, "stub": stub})
    (args.out / "controls.json").write_text(json.dumps(controls, indent=2))
    if len(rows) != 10 or any(not r["reference"]["green"] or r["stub"]["green"] for r in controls):
        print("Reference/stub controls did not validate every task; no live calls made.", flush=True)
        return 2
    print("10 reference solutions passed and 10 incomplete stubs failed in WASI.", flush=True)
    if not args.live:
        return 0
    binary = args.binary.resolve(strict=True)
    manifest = {"catalog_sha256": hashlib.sha256(catalog_raw).hexdigest(),
                "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
                "model": MODEL, "planned_pairs": len(rows), "results": []}
    cli = opencode.executable()
    for i, row in enumerate(rows):
        for arm in (["native", "mcp"] if i % 2 == 0 else ["mcp", "native"]):
            result, candidate = collect(row, arm, args.out, binary, cli)
            if result["rc"] or result["errors"] or not result["steps"] or result["cost"] or result["connected"] != (arm == "mcp"):
                result["status"] = "INCOMPLETE"
            else:
                grade = judge.test("solution", candidate, test_code(row), details=True)
                result.update(status="PASS" if result["changed"] and grade["green"] else "FAIL", grade=grade)
            manifest["results"].append(result)
            (args.out / "results.json").write_text(json.dumps(manifest, indent=2) + "\n")
            if result["status"] == "INCOMPLETE":
                print("Stopped on incomplete or charged attempt; remaining tasks are not scored.", flush=True)
                return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
