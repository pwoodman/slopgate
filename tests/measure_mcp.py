"""Run with paths to one or more SlopGate binaries. Measures stdio bytes, not model tokens."""
import json
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile
from time import perf_counter


def measure(binary):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        (root / "calc.py").write_text(
            "".join(f"def add_{i}(x):\n    return x + {i}\n" for i in range(80)),
            encoding="utf-8",
        )
        with subprocess.Popen(
            [str(Path(binary).resolve()), "--root", tmp, "serve"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        ) as process:
            def call(name, **args):
                request = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                           "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"},
                                      "name": name, "arguments": args}}
                started = perf_counter()
                process.stdin.write(json.dumps(request).encode() + b"\n")
                process.stdin.flush()
                raw = process.stdout.readline()
                elapsed = (perf_counter() - started) * 1000
                result = json.loads(raw)["result"]
                if result["isError"]:
                    raise RuntimeError(result)
                return result["structuredContent"], len(raw), elapsed

            try:
                body, size, _ = call("inspect", path="calc.py", start=1, end=2)
                if body["text"] != "def add_0(x):\n    return x + 0":
                    raise RuntimeError("source missing")
                samples = []
                for _ in range(6):
                    body, response_bytes, ms = call("run_smart", argv=["python", "--version"])
                    if body["exit"] != 0 or not body["stdout_preview"].startswith("Python "):
                        raise RuntimeError(body)
                    samples.append((response_bytes, ms))
                return {"binary": binary, "inspect_bytes": size,
                        "version_bytes": median(b for b, _ in samples[1:]),
                        "version_ms": round(median(t for _, t in samples[1:]), 1)}
            finally:
                process.stdin.close()
                process.wait(timeout=10)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        raise SystemExit("Provide one or more executable paths.")
    for path in sys.argv[1:]:
        print(json.dumps(measure(path)))
