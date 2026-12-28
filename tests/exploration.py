"""Exercise exploratory outlines and exact edit handoff over real MCP stdio."""

import argparse
import hashlib
import json
from pathlib import Path
import tempfile

from latency import session


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--out", type=Path)
    cli = parser.parse_args()
    binary = cli.binary.resolve(strict=True)
    digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    rows = []
    with tempfile.TemporaryDirectory(prefix="slopgate-explore-") as tmp:
        root = Path(tmp)
        (root / "api.py").write_text(
            "def cost(value):\n" + "    value += 123456789\n" * 100 + "    return value\n",
            encoding="utf-8",
        )
        (root / "caller.py").write_text("def total(value):\n    return value\n", encoding="utf-8")
        for options in ({}, {"SLOPGATE_TEXT_ONLY": "1"}):
            with session(binary, root, options) as send:
                catalog, _, _ = send("tools/list")
                inspect = next(tool for tool in catalog["tools"] if tool["name"] == "inspect")
                properties = inspect["inputSchema"]["properties"]
                assert "outline" in properties and "also" in properties
                args = {"path": "api.py", "also": ["caller.py"], "outline": True}
                reply, _, _ = send("tools/call", name="inspect", arguments=args)
                text = reply["content"][0]["text"]
                assert "cost" in text and "total" in text and "123456789" not in text, text
                assert "edit hash" in text, text
                if not options:
                    data = reply["structuredContent"]
                    assert data["related"][0]["path"] == "caller.py"
                    assert "expected_hash" not in data
                partial, _, _ = send(
                    "tools/call", name="inspect",
                    arguments={"path": "api.py", "also": ["missing.py", "../outside.py"], "outline": True},
                )
                partial_text = partial["content"][0]["text"]
                assert "missing.py" in partial_text and "../outside.py" in partial_text
                if not options:
                    assert all("code" in row for row in partial["structuredContent"]["related"])
                exact, _, _ = send(
                    "tools/call", name="inspect", arguments={"path": "api.py", "symbol": "cost"}
                )
                source = exact["content"][0]["text"]
                assert "expected_hash=" in source and "123456789" in source, source
                ordinary, _, _ = send(
                    "tools/call", name="inspect", arguments={"path": "api.py", "also": ["caller.py"]}
                )
                assert len(text.encode()) < len(ordinary["content"][0]["text"].encode())
                print(f"{'text-only' if options else 'structured'}: outline {len(text.encode())} bytes; "
                      f"ordinary {len(ordinary['content'][0]['text'].encode())} bytes")
                rows.append({"mode": "text-only" if options else "structured", "status": "PASS",
                             "outline_bytes": len(text.encode()),
                             "ordinary_bytes": len(ordinary["content"][0]["text"].encode())})
                if not options:
                    path = root / "api.py"
                    original = path.read_text(encoding="utf-8")
                    stale = exact["structuredContent"]["expected_hash"]
                    path.write_text(original + "# changed\n", encoding="utf-8")
                    patch = {"path": "api.py", "expected_hash": stale,
                             "search": "    return value", "replace": "    return value + 1"}
                    try:
                        send("tools/call", name="patch_exact", arguments=patch)
                    except ValueError as error:
                        assert "hash" in str(error).lower(), error
                    else:
                        raise AssertionError("stale hash unexpectedly accepted")
                    assert "return value + 1" not in path.read_text(encoding="utf-8")
                    fresh, _, _ = send("tools/call", name="inspect",
                                       arguments={"path": "api.py", "symbol": "cost"})
                    patch["expected_hash"] = fresh["structuredContent"]["expected_hash"]
                    send("tools/call", name="patch_exact", arguments=patch)
                    assert "return value + 1" in path.read_text(encoding="utf-8")
                    path.write_text(original, encoding="utf-8")
    assert hashlib.sha256(binary.read_bytes()).hexdigest() == digest, "binary changed during test"
    if cli.out:
        cli.out.write_text(json.dumps({"binary_sha256": digest, "status": "PASS",
                                           "complete": True, "results": rows}, indent=2) + "\n",
                               encoding="utf-8")


if __name__ == "__main__":
    main()
