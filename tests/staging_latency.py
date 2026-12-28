"""Measure staged copies, tests and cleanup separately from the post-save check."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
from statistics import median
import subprocess
import tempfile
import time

from automation import session


def digest(data):
    return hashlib.sha256(data).hexdigest()


def measure(binary, parent, count, repeats):
    with tempfile.TemporaryDirectory(dir=parent, prefix="sg-stage-") as tmp:
        root = Path(tmp) / "project"
        root.mkdir()
        subprocess.run([binary, "--root", root, "init"], check=True, capture_output=True)
        policy = root.parent / "trusted.json"
        argv = ["python", "-m", "unittest", "check_api"]
        defaults = json.loads((root / ".slopgate/policy.json").read_bytes())
        policy.write_text(json.dumps(dict(defaults, allowed_commands=[argv])))
        target = root / "price.py"
        old = b"def price(n):\n    return n - 1\n"
        new = old.replace(b"n - 1", b"n + 1")
        tests = b"""import unittest
from price import price
class Public(unittest.TestCase):
    def test_price(self): self.assertEqual(price(5), 6)
    def test_zero(self): self.assertEqual(price(0), 1)
"""
        (root / "check_api.py").write_bytes(tests)
        for i in range(count - 2):
            folder = root / f"pkg_{i//250:04}"
            if i % 250 == 0:
                folder.mkdir()
            (folder / f"f{i:05}.py").write_bytes(f"def extra_{i}(n): return n + {i}\n".encode())
        stage = dict(argv=argv, require_isolation=False,
                     inputs=[dict(path="check_api.py", hash=digest(tests))])
        with session(binary, root, policy, timeout=120) as (call, _, __):
            def cycle():
                target.write_bytes(old)
                page = call("inspect", path=target.name, full=True)
                assert page["expected_hash"] == digest(old)
                start = time.perf_counter()
                result = call("patch_exact", path=target.name, full=True, expected_hash=digest(old),
                              scoped=dict(stage=stage, edits=[dict(line=2, body="return n + 1")],
                                          invariants_to_preserve=["Keep the signature of price"]))
                patched = time.perf_counter()
                assert result["staged"] and target.read_bytes() == new
                phases = result["timing_ms"]["trials"]
                assert len(phases) == 3
                post = time.perf_counter()
                receipt = call("run_smart", argv=argv, full=True)
                end = time.perf_counter()
                assert receipt["outcome"] == "tests_passed" and receipt["test_passed"] == 2
                return dict(patch_ms=round(1000 * (patched - start), 2),
                            post_ms=round(1000 * (end - post), 2),
                            capture_ms=result["timing_ms"]["capture"],
                            **{key + "_ms": sum(t[key] for t in phases)
                               for key in ("copy", "snapshot", "run", "cleanup")})

            warmup = cycle()
            runs = [cycle() for _ in range(repeats)]
            return dict(files=count, warmup=warmup, runs=runs,
                        median={k: median(r[k] for r in runs) for k in warmup})


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--size", type=int, action="append")
    p.add_argument("--system-temp", action="store_true")
    p.add_argument("--repeats", type=int, default=5)
    p.add_argument("--enforce", action="store_true", help="Apply local 100 and 1,000 file targets")
    args = p.parse_args()
    if args.out.exists() or args.repeats < 1 or any(n < 2 or n > 4096 for n in args.size or []):
        p.error("Use fresh output, positive repeats and sizes from 2 to 4096")
    exe = args.binary.resolve(strict=True)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    base = Path(tempfile.gettempdir()) if args.system_temp else args.out.resolve().parent
    report = dict(binary_sha256=digest(exe.read_bytes()), python=platform.python_version(),
                  system_temp=args.system_temp, drive=base.drive, results=[])
    for size in args.size or [2, 100, 1000]:
        row = measure(exe, base, size, args.repeats)
        print(size, row["median"], flush=True)
        report["results"].append(row)
        args.out.write_text(json.dumps(report, indent=2) + "\n")
    for row in report["results"]:
        limit = {100: 3000, 1000: 15000}.get(row["files"])
        if args.enforce and limit and row["median"]["patch_ms"] >= limit:
            raise SystemExit(f"Staged patch exceeded {limit} ms")
