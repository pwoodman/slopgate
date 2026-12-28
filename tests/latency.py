"""Measure real persistent stdio requests. No model token estimates or fake model time."""

import argparse
from contextlib import contextmanager
from pathlib import Path
import math
import statistics
import subprocess as sp
import tempfile
import hashlib
import json
import time
import os
import platform

ROOT = Path(__file__).resolve().parents[1]


@contextmanager
def session(binary, root, options):
    env = {
        k: v
        for k, v in os.environ.items()
        if k not in ("SLOPGATE_PROFILE", "SLOPGATE_COMPACT", "SLOPGATE_TEXT_ONLY")
    }
    env.update(options)
    with sp.Popen(
        [str(binary), "--root", str(root), "serve"],
        cwd=root,
        stdin=sp.PIPE,
        stdout=sp.PIPE,
        env=env,
    ) as child:
        i = 0

        def send(method, **params):
            nonlocal i
            i += 1
            frame = dict(
                jsonrpc="2.0",
                id=i,
                method=method,
                params={
                    **params,
                    "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"},
                },
            )
            start = time.perf_counter()
            child.stdin.write((json.dumps(frame) + "\n").encode())
            child.stdin.flush()
            line = child.stdout.readline()
            elapsed = (time.perf_counter() - start) * 1000
            result = json.loads(line)["result"]
            if result.get("isError"):
                raise ValueError(str(result)[:350])
            return result, len(line), elapsed

        try:
            send.pid = child.pid
            yield send
        finally:
            child.stdin.close()
            try:
                child.wait(timeout=10)
            except sp.TimeoutExpired:
                child.kill()
                raise


def catalogue(binary, root):
    summary = {}
    for mode, env in [
        ("default", {}),
        ("compact", {"SLOPGATE_COMPACT": "1"}),
        ("repair", {"SLOPGATE_PROFILE": "repair"}),
    ]:
        with session(binary, root, env) as send:
            size = 0
            tools = []
            params = {}
            for _ in range(10):
                result, length, _ = send("tools/list", **params)
                size += length
                tools.extend(t["name"] for t in result["tools"])
                if "nextCursor" not in result:
                    break
                params = {"cursor": result["nextCursor"]}
            if not tools or len(tools) != len(set(tools)) or "nextCursor" in result:
                raise ValueError("invalid tool discovery")
            summary[mode] = {"wire_bytes": size, "tools": len(tools)}
    return summary


def samples(raw):
    return dict(
        runs=len(raw),
        median_ms=round(statistics.median(raw), 3),
        p95_ms=round(sorted(raw)[math.ceil(len(raw) * 0.95) - 1], 3),
        max_ms=round(max(raw), 3),
    )


def benchmark(binary, count, repeats):
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="sg-latency-") as tmp:
        root = Path(tmp)
        data = {
            "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
            "host": [
                platform.system(),
                platform.release(),
                platform.machine(),
                os.cpu_count(),
            ],
            "files": count,
            "catalogue": catalogue(binary, root),
        }
        for i in range(count):
            directory = root / f"pkg{i // 250:04}"
            if i % 250 == 0:
                directory.mkdir()
            (directory / f"f{i:05}.py").write_text(
                f"def compute_{i}(n):\n    return n + {i}\n"
            )
        file = "pkg0000/f00000.py"
        (root / "pkg0000/f00001.py").write_text(
            "from .f00000 import compute_0\ndef task(n): return compute_0(n)\n"
        )
        with session(binary, root, {}) as send:

            def request(name, **args):
                response, size, ms = send("tools/call", name=name, arguments=args)
                body = response["structuredContent"]
                if body.get("status") == "UNVERIFIED":
                    raise ValueError("unverified response")
                return body, size, ms

            def impact():
                body, _, ms = request(
                    "impact", paths=[file], direction="reverse", depth=2
                )
                if not any(h["node"] == "pkg0000/f00001.py" for h in body["hits"]):
                    raise ValueError("missed dependency")
                return ms

            data["cold_impact_ms"] = round(impact(), 3)
            impact()
            data["warm_impact"] = samples([impact() for _ in range(repeats)])
            times = []
            for i in range(repeats + 1):
                path = f"pkg{i // 250:04}/f{i:05}.py"
                body, _, ms = request("inspect", path=path, start=1, end=1)
                if not body["text"].startswith(("def ", "from ")):
                    raise ValueError("no source")
                if i:
                    times.append(ms)
            data["range"] = samples(times)
            # Change one source on each verification. No commands run and no acceptance is claimed.
            gate = []
            for i in range(repeats + 1):
                (root / file).write_text(f"def compute_0(n): return n + {i}\n")
                response, _, ms = send(
                    "tools/call", name="verify_slop", arguments={"scope": "pkg0000/"}
                )
                body = response["structuredContent"]
                if body["status"] != "PASS" or "findings" not in body:
                    raise ValueError(str(body)[:250])
                if i:
                    gate.append(ms)
            data["partial_static_gate"] = dict(samples(gate), status="PASS")
            # Reverse references must also disappear during the same server session.
            (root / "pkg0000/f00001.py").write_text("def task(n): return n\n")
            body, _, _ = request("impact", paths=[file], direction="reverse", depth=2)
            if any(h["node"] == "pkg0000/f00001.py" for h in body["hits"]):
                raise ValueError("stale reverse dependency")
            data["invalidated"] = True
            if os.name == "nt":
                proc = sp.check_output(
                    [
                        "powershell.exe",
                        "-NoProfile",
                        "-NonInteractive",
                        "-Command",
                        f"(Get-Process -Id {send.pid}).WorkingSet64",
                    ],
                    timeout=8,
                )
                rss = int(proc)
            else:
                rss = (
                    int(
                        sp.check_output(
                            ["ps", "-o", "rss=", "-p", str(send.pid)], timeout=8
                        )
                    )
                    * 1024
                )
            data["idle_resident_mib"] = round(rss / (1024**2), 2)
        return data


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--size", type=int, default=10000)
    p.add_argument("--repeats", type=int, default=30)
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    if args.out.exists() or args.repeats < 1 or args.size < args.repeats + 1:
        p.error("choose a fresh output and at least one file per sample plus warmup")
    data = benchmark(args.binary.resolve(strict=True), args.size, args.repeats)
    print(json.dumps(data))
    args.out.write_text(json.dumps(data, indent=2) + "\n")
