"""Paired local stdio cost sample. Measures rendered bytes, without estimating tokens."""
import argparse
import hashlib
import json
import statistics
import tempfile
import time
from pathlib import Path

from automation import check, session, write


def measure(exe):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        write(root, {
            "sample.ts": "export const cache = new Map();\n" + "".join(
                f"export function value{i}(n:number){{return n+{i};}}\n" for i in range(300)),
            "tests/test_prices.py": "import unittest\nclass Prices(unittest.TestCase):\n"
            + "".join(f"    def test_case{i}(self): self.assertEqual(2, {i+5})\n" for i in range(12)),
        })
        with session(exe, root) as (_, send, __):
            def measure_call(name, **args):
                start = time.perf_counter()
                result = send("tools/call", {"name": name, "arguments": args})
                ms = (time.perf_counter() - start) * 1000
                check(not result["isError"], result)
                return result["structuredContent"], len(result["content"][0]["text"].encode()), ms

            samples = []
            for i in range(21):
                body, _, ms = measure_call("inspect", path="sample.ts", start=1+i*10, end=10+i*10)
                check("text" in body and f"value{i*10}" in body["text"], body)
                samples.append(ms)
            probe_times = []
            for _ in range(7):
                body, _, ms = measure_call("probe", kind="review", target="sample.ts")
                check(body["total"] == 0, body)
                probe_times.append(ms)
            write(root, {"sample.ts": "export async function f(){return fetch(url)}"})
            body, _, _ = measure_call("probe", kind="review", target="sample.ts")
            check(any(i["check"] == "api_response" for i in body["items"]), body)
            sizes = []
            ids = set()
            for _ in range(3):
                body, size, _ = measure_call("run_smart", argv="python -m unittest discover -s tests".split())
                check(body["status"] == "FAIL" and body["test_failed"] == 12, body)
                ids.add(body["id"])
                sizes.append(size)
            check(len(ids) == 3, "A command was skipped")
            check(sizes[1] < sizes[0] and sizes[2] < sizes[0], sizes)
            return dict(warm_probe_ms=round(statistics.median(probe_times[1:]), 3),
                        first_probe_ms=round(probe_times[0], 3), warm_page_ms=round(statistics.median(samples[1:]), 3),
                        first_page_ms=round(samples[0], 3), failure_bytes=sizes)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--previous", type=Path)
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    report = {}
    builds = [("candidate", args.binary)]
    if args.previous:
        builds.insert(0, ("previous", args.previous))
    for key, exe in builds:
        report[key] = dict(binary_sha256=hashlib.sha256(exe.read_bytes()).hexdigest(), runs=[])
    for key, exe in builds + builds[::-1]:
        report[key]["runs"].append(measure(exe.resolve()))
    args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
    print(report)
