"""Run a paired correctness and range-read comparison. No speed credit on bad answers."""

import argparse
from pathlib import Path
import hashlib
import json
import tempfile

from latency import ROOT, samples, session


def sha(data):
    return hashlib.sha256(data).hexdigest()


def trial(exe):
    with tempfile.TemporaryDirectory(prefix="sg-nav-", dir=ROOT / "target") as tmp:
        root = Path(tmp)
        for i in range(1000):
            pkg = root / f"pkg{i // 250:04}"
            if i % 250 == 0:
                pkg.mkdir()
            (pkg / f"f{i:05}.py").write_text(
                f"def compute_{i}(n):\n    return n + {i}\n"
            )
        focus = "pkg0000/f00000.py"
        uses = {"relative": "pkg0000/f00001.py", "absolute": "pkg0001/f00250.py"}
        (root / uses["relative"]).write_text(
            "from .f00000 import compute_0\ndef task(n): return compute_0(n)\n"
        )
        (root / uses["absolute"]).write_text(
            "from pkg0000.f00000 import compute_0\ndef task(n): return compute_0(n)\n"
        )
        with session(exe, root, {}) as send:

            def impact():
                reply, _, _ = send(
                    "tools/call",
                    name="impact",
                    arguments=dict(paths=[focus], direction="reverse", depth=2),
                )
                data = reply["structuredContent"]
                if data.get("incomplete") or data.get("next_cursor"):
                    raise ValueError("partial dependency report")
                return {h["node"] for h in data["hits"]}

            hits = impact()
            found = {k: v in hits for k, v in uses.items()}
            times = []
            for i in range(31):
                path = f"pkg0000/f{i:05}.py"
                source = (root / path).read_bytes()
                reply, _, elapsed = send(
                    "tools/call",
                    name="inspect",
                    arguments=dict(path=path, start=1, end=1),
                )
                data = reply["structuredContent"]
                if (
                    data["path"] != path
                    or data["from"] != 1
                    or data["to"] != 1
                    or data["text"] != source.decode().splitlines()[0]
                    or data["expected_hash"] != sha(source)
                ):
                    raise ValueError("wrong range or hash")
                if i:
                    times.append(elapsed)
            for filename in uses.values():
                (root / filename).write_text("def task(n): return n\n")
            remaining = impact()
            stale = [k for k, v in uses.items() if v in remaining]
            return dict(
                imports=found,
                stale=stale,
                impact_status="PASS" if all(found.values()) and not stale else "FAIL",
                range_status="PASS",
                range_ms=times,
            )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", required=True, type=Path)
    p.add_argument("--previous", required=True, type=Path)
    p.add_argument("--out", required=True, type=Path)
    args = p.parse_args()
    if args.out.exists():
        p.error("use a fresh output path")
    builds = dict(
        current=args.binary.resolve(strict=True),
        previous=args.previous.resolve(strict=True),
    )
    report = dict(
        binary_sha256=sha(builds["current"].read_bytes()),
        previous_sha256=sha(builds["previous"].read_bytes()),
        files=1000,
        results=[],
    )
    if report["binary_sha256"] == report["previous_sha256"]:
        p.error("use distinct binaries")
    args.out.parent.mkdir(exist_ok=True, parents=True)
    for key in ("previous", "current", "current", "previous"):
        row = trial(builds[key])
        report["results"].append(dict(build=key, **row))
        print(key, row["imports"], row["stale"], samples(row["range_ms"]), flush=True)
        args.out.write_text(json.dumps(report, indent=2) + "\n")
    report["ranges"] = {
        k: samples(
            [v for r in report["results"] if r["build"] == k for v in r["range_ms"]]
        )
        for k in builds
    }
    args.out.write_text(json.dumps(report, indent=2) + "\n")
    return int(
        any(
            r["impact_status"] != "PASS"
            for r in report["results"]
            if r["build"] == "current"
        )
    )


if __name__ == "__main__":
    raise SystemExit(main())
