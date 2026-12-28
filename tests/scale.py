"""Cold and warm parity plus a same-size same-mtime edit, rename and cache corruption."""

import argparse
import json
import hashlib
from pathlib import Path
from tempfile import TemporaryDirectory
import os
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]


def measure(binary, count):
    base = (ROOT / "target").resolve()
    with TemporaryDirectory(prefix="sg-scale-", dir=base) as tmp:
        root = Path(tmp)
        for i in range(count):
            directory = root / f"pkg_{i // 250:04}"
            if i % 250 == 0:
                directory.mkdir()
            (directory / f"service_{i:06}.py").write_bytes(
                f"def price_{i:06}(qty):\n    return qty * {i + 1}\n".encode()
            )
        cache = root / ".slopgate/index.v3"
        manifest = cache / "manifest.json"

        def check_cache():
            raw = manifest.read_bytes()
            shards = json.loads(raw)["shards"]
            if not shards or len(set(shards)) != len(shards):
                raise ValueError("empty or duplicate shards")
            total = len(raw)
            for key in shards:
                if len(key) != 64 or any(ch not in "0123456789abcdef" for ch in key):
                    raise ValueError("invalid shard name")
                data = (cache / key).read_bytes()
                if hashlib.sha256(data).hexdigest() != key:
                    raise ValueError("stale or corrupt shard")
                total += len(data)
            return hashlib.sha256(raw).hexdigest(), total, shards

        def snapshot():
            req = dict(
                jsonrpc="2.0",
                id=1,
                method="tools/call",
                params={
                    "name": "repo_map",
                    "arguments": {"max_lines": 20},
                    "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"},
                },
            )
            start = time.perf_counter()
            p = subprocess.run(
                [binary, "--root", root, "serve"],
                input=(json.dumps(req) + "\n").encode(),
                capture_output=True,
                check=True,
                timeout=600,
            )
            elapsed = time.perf_counter() - start
            response = json.loads(p.stdout)["result"]
            body = response["structuredContent"]
            if (
                response["isError"]
                or len(body["lines"]) + body["omitted_files"] != count
            ):
                raise ValueError(str(body)[:260])
            digest, _, _ = check_cache()
            return round(elapsed, 3), digest, body

        cold = snapshot()
        warm = snapshot()
        if cold[1:] != warm[1:]:
            raise ValueError("warm result mismatch")
        source = root / "pkg_0000/service_000000.py"
        stamp = source.stat()
        source.write_bytes(source.read_bytes().replace(b"price_", b"total_"))
        os.utime(source, ns=(stamp.st_atime_ns, stamp.st_mtime_ns))
        changed = snapshot()
        if changed[1] == warm[1] or changed[2]["lines"][0]["symbols"] != [
            "total_000000"
        ]:
            raise ValueError("same-size update ignored")
        source.rename(root / "pkg_0000/renamed.py")
        renamed = snapshot()
        if (
            renamed[1] == changed[1]
            or renamed[2]["lines"][0]["path"] != "pkg_0000/renamed.py"
        ):
            raise ValueError("rename ignored")
        _, size, shards = check_cache()
        (cache / shards[0]).write_bytes(b"broken")
        repaired = snapshot()
        if repaired[1:] != renamed[1:]:
            raise ValueError("shard recovery mismatch")
        manifest.write_bytes(b"broken")
        rebuilt = snapshot()
        if rebuilt[1:] != renamed[1:]:
            raise ValueError("rebuild mismatch")
        return dict(
            files=count,
            cold_s=cold[0],
            warm_s=warm[0],
            changed_s=changed[0],
            renamed_s=renamed[0],
            rebuild_s=rebuilt[0],
            repair_shard_s=repaired[0],
            shards=len(shards),
            cache_bytes=size,
            parity=True,
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--size", type=int, action="append")
    args = parser.parse_args()
    if args.out.exists():
        parser.error("choose a fresh output file")
    binary = args.binary.resolve(strict=True)
    report = dict(
        binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(), results=[]
    )
    for size in args.size or [1000, 10000, 100000]:
        row = measure(binary, size)
        print(row, flush=True)
        report["results"].append(row)
        args.out.write_text(json.dumps(report, indent=2) + "\n")
