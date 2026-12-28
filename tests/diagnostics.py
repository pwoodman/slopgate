"""Measure repeated errors in a shared header without losing the underlying log."""

import argparse
import hashlib
import json
import tempfile
from pathlib import Path

from automation import check, session, write


def run(exe, root):
    units = ["billing.c", "orders.c", "refund.c"]
    write(root, {name: '#include "shared.h"\n' for name in units})
    write(root, {"shared.h": "#error missing tax policy\n#error missing fee policy\n"})
    with session(exe, root) as (call, send, _):
        reply = send(
            "tools/call",
            {
                "name": "run_smart",
                "arguments": {
                    "argv": ["clang", "-fsyntax-only", "-fno-caret-diagnostics", *units]
                },
            },
        )
        result = reply["structuredContent"]
        text = reply["content"][0]["text"]
        check(
            result["status"] == "FAIL" and result["exit"] == 1 and result["id"] in text,
            text,
        )
        log = call("read_log", log_id=result["id"], stream="stderr", count=80)
        raw = "\n".join(log["lines"])
        for item in ["missing tax policy", "missing fee policy"]:
            check(raw.count(item) == 3 and item in text, (raw, text))
        return {
            "sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
            "rendered_bytes": len(text.encode()),
            "raw_bytes": len(raw.encode()),
            "errors": raw.count("error:"),
            "groups": text.count("(x3)"),
        }


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--previous", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        before = run(args.previous.resolve(), Path(tmp))
        after = run(args.binary.resolve(), Path(tmp))
    print(before, after)
    check(
        before["raw_bytes"] == after["raw_bytes"]
        and before["errors"] == after["errors"] == 6
        and after["groups"] >= 2
        and after["rendered_bytes"] < before["rendered_bytes"],
        "diagnostics changed",
    )
    with args.out.open("x") as out:
        json.dump(
            {"binary_sha256": after["sha256"], "previous": before, "current": after},
            out,
            indent=2,
        )
