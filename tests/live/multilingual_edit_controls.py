"""Exercise guarded edits on catalog prompts, without executing code or a model.

These are transport/integrity controls, not solutions to the coding problems.
"""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

import bench

EXTENSIONS = {"adb": ".adb", "clj": ".clj", "cpp": ".cpp", "cs": ".cs", "d": ".d",
              "dart": ".dart", "elixir": ".exs", "go": ".go", "hs": ".hs", "java": ".java",
              "jl": ".jl", "js": ".js", "lua": ".lua", "ml": ".ml", "php": ".php",
              "pl": ".pl", "r": ".R", "rb": ".rb", "rkt": ".rkt", "rs": ".rs",
              "scala": ".scala", "sh": ".sh", "swift": ".swift", "ts": ".ts", "python": ".py"}


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def check(row):
    item = {"language": row["language"], "id": row["id"], "status": "UNVERIFIED"}
    data = row["prompt"].encode("utf8")
    try:
        with tempfile.TemporaryDirectory(prefix="sg-multi-") as folder:
            root = Path(folder)
            # A matching extension exercises language detection where available;
            # successful text editing is not proof of parsing or compilation.
            file = root / ("source" + EXTENSIONS[row["language"]])
            file.write_bytes(data)
            before = bench.call(root, "inspect", path=file.name)
            if before["expected_hash"] != sha(data):
                raise RuntimeError("inspect digest mismatch")
            source = data.decode("utf8")
            if not source:
                raise ValueError("empty prompt")
            # Whitespace edit is uniquely anchored by the complete prompt.
            result = bench.call(root, "patch_exact", path=file.name, search=source,
                                replace=source + "\n", expected_hash=sha(data))
            expected = data + b"\n"
            if file.read_bytes() != expected or result["after_hash"] != sha(expected):
                raise RuntimeError("patched bytes mismatch")
            try:
                bench.call(root, "patch_exact", path=file.name, search=source,
                           replace=source + "!", expected_hash=sha(data))
            except RuntimeError as exc:
                if "hash_conflict" in str(exc) and file.read_bytes() == expected:
                    return dict(item, status="PASS")
                raise
            raise RuntimeError("stale patch was accepted")
    except (OSError, ValueError, RuntimeError, KeyError, subprocess.SubprocessError) as exc:
        return dict(item, status="FAIL", reason=str(exc)[:200])


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--catalog", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--binary", type=Path, default=bench.BINARY)
    args = p.parse_args()
    if args.out.exists():
        p.error("use a fresh output path")
    raw = args.catalog.read_bytes()
    catalog = json.loads(raw)
    bench.BINARY = args.binary.resolve(strict=True)
    with ThreadPoolExecutor(max_workers=4) as pool:
        rows = list(pool.map(check, catalog["rows"]))
    result = {"catalog_sha256": sha(raw), "binary_sha256": sha(bench.BINARY.read_bytes()),
              "planned": len(catalog["rows"]), "complete": len(rows) == len(catalog["rows"]),
              "kind": "known whitespace edits and stale-hash controls; no model or code execution",
              "results": rows}
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(result, indent=2) + "\n", encoding="utf8")
    print(Counter(row["status"] for row in rows), flush=True)
    return 1 if any(row["status"] != "PASS" for row in rows) else 0


if __name__ == "__main__":
    raise SystemExit(main())
