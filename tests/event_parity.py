"""Persistent navigation under file events, compared to a fresh process on an independent tree."""

import argparse
import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path

from latency import samples, session


def run(exe, root):
    def git(*args):
        subprocess.run(
            [
                "git",
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=tests@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.autocrlf=false",
                *args,
            ],
            cwd=root,
            check=True,
            capture_output=True,
            timeout=30,
        )

    for i in range(1000):
        (root / f"file{i}.py").write_bytes(b"value=1\n")
    consumer = root / "consumer.py"
    importing = b"from file0 import value\n"
    other = b"from file1 import value\n"
    consumer.write_bytes(importing)
    git("init", "-q")
    git("add", ".")
    git("commit", "-qm", "imports")
    git("branch", "with-reference")
    consumer.write_bytes(other)
    git("commit", "-qam", "removed")
    git("branch", "without-reference")
    git("switch", "-q", "with-reference")

    def query(send, expected):
        result, _, ms = send(
            "tools/call",
            name="impact",
            arguments={"paths": ["file0.py"], "direction": "reverse", "depth": 1},
        )
        body = result["structuredContent"]
        got = sorted(hit["node"] for hit in body["hits"] if "::" not in hit["node"])
        if body.get("incomplete") or body.get("next_cursor") or got != expected:
            raise ValueError((got, expected))
        return ms

    steps = []
    with session(exe, root, {}) as send:
        expected = ["consumer.py"]
        cold = query(send, expected)
        query(send, expected)
        timing = samples([query(send, expected) for _ in range(30)])
        before = consumer.stat()
        consumer.write_bytes(other)
        os.utime(consumer, ns=(before.st_atime_ns, before.st_mtime_ns))
        steps.append(query(send, []))
        consumer.write_bytes(importing)
        git("switch", "-q", "without-reference")
        steps.append(query(send, []))
        git("switch", "-q", "with-reference")
        steps.append(query(send, expected))
        renamed = root / "renamed.py"
        consumer.rename(renamed)
        steps.append(query(send, ["renamed.py"]))
        renamed.unlink()
        steps.append(query(send, []))
        # Generate a burst of real notifications. No assumption that the OS drops any.
        for i in range(1000):
            (root / f"file{i}.py").write_bytes(b"value=2\n")
        consumer.write_bytes(importing)
        steps.append(query(send, expected))
    return {
        "cold_ms": round(cold, 3),
        "warm": timing,
        "after_change_ms": [round(v, 3) for v in steps],
    }


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--previous", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    report = {
        "binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        "previous_sha256": hashlib.sha256(args.previous.read_bytes()).hexdigest(),
        "results": [],
    }
    for key in ("previous", "binary", "binary", "previous"):
        with tempfile.TemporaryDirectory(prefix="sg-events-") as tmp:
            row = run(getattr(args, key).resolve(), Path(tmp))
            report["results"].append({"build": key, **row})
            print(key, row, flush=True)
    with args.out.open("x") as out:
        json.dump(report, out, indent=2)
