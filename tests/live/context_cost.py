"""Offline SWE-bench Multilingual reference-location control. Never runs project code."""

import argparse
import json
import subprocess
import tempfile
from pathlib import Path

import bench
import corpus
import tiktoken
from source_parity import parse_file, require


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.out.exists():
        parser.error("choose a new output file")
    binary = bench.BINARY.resolve()
    digest = corpus.sha(binary.read_bytes())
    prior = json.loads(
        (bench.ROOT / "docs/benchmarks/implementation/corpus.json").read_bytes()
    )
    require(
        prior["binary_sha256"] == digest and prior["sha256"] == corpus.DIGEST,
        "wrong evidence version",
    )
    proofs = {r["id"]: r for r in prior["reference_edit_controls"]}
    tasks = corpus.load()
    split = corpus.split(tasks)
    dev = [r for r in tasks if split[r["instance_id"]] == "development"]
    require(set(proofs) == {r["instance_id"] for r in dev}, "missing development case")
    enc = tiktoken.get_encoding("o200k_base")

    def cost(text):
        return len(enc.encode_ordinary(text))

    report = {
        "binary_sha256": digest,
        "dataset_sha256": corpus.DIGEST,
        "fixture_sha256": corpus.sha(Path(__file__).read_bytes()),
        "encoding": enc.name,
        "planned": len(dev),
        "model_calls": 0,
        "known_locations": True,
        "results": [],
    }
    for task in dev:
        key = task["instance_id"]
        change = corpus.first_change(task)
        if not change:
            report["results"].append({"id": key, "status": "no eligible file"})
            continue
        path = change[0]
        data = corpus.source_file(task, path, bench.ROOT / "target/corpus-files", False)
        require(corpus.sha(data) == proofs[key]["source_sha256"], "source changed")
        hunks, _ = parse_file(task, path)
        source = data.decode().replace("\r\n", "\n")
        lines = source.split("\n")
        total = 0
        matched = 0
        exact = True
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            name = "source" + Path(path).suffix
            (root / name).write_bytes(data)
            for start, old, _ in hunks:
                old = old.replace("\r\n", "\n")
                required = old.removesuffix("\n")
                count = required.count("\n") + 1
                if required != "\n".join(lines[start : start + count]):
                    require(source.count(old) == 1, "ambiguous location")
                    start = source.count("\n", 0, source.index(old))
                require(
                    required == "\n".join(lines[start : start + count]),
                    "invalid location",
                )
                matched += cost(required)
                req = {"path": name, "start": start + 1, "end": start + count}
                frame = {
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "inspect",
                        "arguments": req,
                        "_meta": {
                            "io.modelcontextprotocol/protocolVersion": "2026-07-28"
                        },
                    },
                }
                reply = json.loads(
                    subprocess.check_output(
                        [binary, "--root", root, "serve"],
                        input=(json.dumps(frame) + "\n").encode(),
                        timeout=20,
                    )
                )["result"]
                require(not reply["isError"], "inspect failed")
                body = reply["structuredContent"]
                require(body.get("expected_hash") == corpus.sha(data), "guard lost")
                if (
                    body.get("text") != required
                    or body.get("truncated")
                    or body.get("redacted")
                ):
                    exact = False
                total += cost(json.dumps(req, separators=(",", ":"))) + cost(
                    reply["content"][0]["text"]
                )
        full = cost(data.decode())
        report["results"].append(
            {
                "id": key,
                "status": "exact" if exact else "fallback",
                "source_sha256": corpus.sha(data),
                "hunks": len(hunks),
                "full": full,
                "raw_ranges": matched,
                "targeted": total + (0 if exact else full),
            }
        )
    rows = [r for r in report["results"] if "full" in r]
    report["summary"] = {
        k: sum(r[k] for r in rows) for k in ("full", "raw_ranges", "targeted", "hunks")
    }
    report["summary"].update(
        files=len(rows),
        exact=sum(r["status"] == "exact" for r in rows),
        smaller=sum(r["targeted"] < r["full"] for r in rows),
    )
    args.out.write_text(json.dumps(report, indent=2) + "\n")
    print(report["summary"])


if __name__ == "__main__":
    main()
