"""Compare two SlopGate navigation strategies on the same deterministic, late match."""

import argparse
import hashlib
import json
import tempfile
from pathlib import Path

from latency import session


def measure(binary, root, search):
    calls = 0
    size = 0
    symbol = "compute_fee"
    with session(binary, root, {"SLOPGATE_COMPACT": "1"}) as send:

        def call(tool, **args):
            nonlocal calls, size
            result, length, _ = send("tools/call", name=tool, arguments=args)
            calls += 1
            size += length
            return result["structuredContent"]

        paths = []
        if search:
            page = call("repo_map", query=symbol)
            if page["total_matches"] != 1 or page["lines"][0]["symbol"] != symbol:
                raise ValueError("incorrect search result")
            paths.append(page["lines"][0]["path"])
        else:
            cursor = {}
            pending = []
            for _ in range(60):
                page = call("repo_map", **cursor)
                for row in page["lines"]:
                    if symbol in row["symbols"]:
                        paths.append(row["path"])
                    elif row.get("more_symbols"):
                        pending.append(row["path"])
                if not page.get("next_cursor"):
                    break
                cursor = {"cursor": page["next_cursor"]}
            else:
                raise ValueError("map did not terminate")
            for i in range(0, len(pending), 3):
                group = pending[i : i + 3]
                outline = call("inspect", path=group[0], also=group[1:], outline=True)
                for file in [outline, *outline.get("related", [])]:
                    if file["truncated"]:
                        raise ValueError("incomplete baseline outline")
                    if symbol in file["outline"]:
                        paths.append(file["path"])

        if paths != ["f059.py"]:
            raise ValueError("wrong file")
        source = call("inspect", path=paths[0], symbol=symbol)
        if (
            "return x + 59" not in source["text"]
            or source["expected_hash"]
            != hashlib.sha256((root / paths[0]).read_bytes()).hexdigest()
        ):
            raise ValueError("incorrect edit handoff")
    return {"calls": calls, "response_bytes": size, "status": "PASS"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for i in range(60):
            last = "compute_fee" if i == 59 else f"final_{i}"
            code = "".join(f"def aux{j}(x):\n    return x + {j}\n" for j in range(7))
            (root / f"f{i:03}.py").write_bytes(
                (code + f"def {last}(x):\n    return x + {i}\n").encode()
            )
        results = {
            "binary_sha256": digest,
            "files": 60,
            "map_and_outlines": measure(binary, root, False),
            "query": measure(binary, root, True),
        }
    if hashlib.sha256(binary.read_bytes()).hexdigest() != digest:
        raise ValueError("binary changed during measurement")
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
