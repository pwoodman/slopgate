"""Exercise automatic client negotiation over real stdio, with no model or user settings."""

import argparse
import hashlib
import json
import os
import re
import subprocess as sp
import tempfile
from pathlib import Path

import bench
from protocol_cost import check, run


def probe(root, binary, client, count, structured, env, modern=False):
    data = b"def price(x): return x + 1\n"
    (root / "price.py").write_bytes(data)
    (root / "customer.py").write_text("from price import price as quote\ncharge = quote(4)\n",encoding="utf8")
    lines = []

    def frame(i, method, **args):
        if modern:
            args["_meta"] = {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientInfo": {"name": client},
            }
        lines.append(
            json.dumps({"jsonrpc": "2.0", "id": i, "method": method, "params": args})
        )

    if not modern:
        frame(
            0,
            "initialize",
            clientInfo={"name": client, "version": "1.19.6"},
            protocolVersion="2025-11-25",
            capabilities={},
        )
        lines.append('{"jsonrpc":"2.0","method":"notifications/initialized"}')
    frame(1, "tools/list")
    frame(2, "tools/call", name="inspect", arguments={"path": "price.py", "also": ["customer.py"]})
    frame(3, "tools/call", name="inspect", arguments={"path": "price.py", "full": True})
    frame(
        4,
        "tools/call",
        name="patch_exact",
        arguments={
            "path": "price.py",
            "expected_hash": "wrong",
            "search": "price",
            "replace": "cost",
        },
    )
    frame(5, "tools/list", cursor=f"v1:{count + 1}")
    frame(8, "resources/list")
    frame(9, "resources/templates/list")
    frame(10, "server/discover")
    if modern:
        client = "anonymous"
    else:
        frame(
            6,
            "initialize",
            clientInfo={"name": "anonymous"},
            protocolVersion="2025-11-25",
        )
        lines.append('{"jsonrpc":"2.0","method":"notifications/initialized"}')
    frame(7, "tools/list")
    proc = sp.run(
        [binary, "--root", root, "serve"],
        input=("\n".join(lines) + "\n").encode(),
        env=env,
        capture_output=True,
        timeout=20,
        check=True,
    )
    rows = [json.loads(x) for x in proc.stdout.splitlines()]
    check(
        sorted(r["id"] for r in rows) == list(range(int(modern), 6)) +
        ([7, 8, 9, 10] if modern else [6, 7, 8, 9, 10]),
        "unexpected frames",
    )
    results = {r["id"]: r.get("result") for r in rows}
    check({r["uri"] for r in results[8]["resources"]} ==
          {"slopgate://task/current", "slopgate://findings/open", "slopgate://policy/summary",
           "slopgate://repo/map"}, "resources/list")
    check([r["uriTemplate"] for r in results[9]["resourceTemplates"]] ==
          ["slopgate://logs/{id}"], "resources/templates/list")
    discovery = results[10]
    check(discovery["supportedVersions"][0] == "2026-07-28"
          and discovery["ttlMs"] == 0 and discovery["cacheScope"] == "private"
          and discovery["resultType"] == "complete", discovery)
    check(len(results[1]["tools"]) == count, "wrong catalog")
    for page in (results[1], results[7]):
        check(page["ttlMs"] == 0 and page["cacheScope"] == "private", page)
    check(("structuredContent" in results[2]) == structured, "wrong representation")
    check("price.py:1 price(x) <- customer.py:2 charge = quote(4)" in results[2]["content"][0]["text"], "missing automatic caller context")
    if structured:
        check(len(results[2]["structuredContent"]["call_sites"])==1, "missing structured caller context")
    check(
        results[3]["structuredContent"]["expected_hash"]
        == hashlib.sha256(data).hexdigest()
        and (
            re.search(
                r"expected_hash=v[a-f0-9]{16}\n", results[2]["content"][0]["text"]
            )
            if env.get("SLOPGATE_PROFILE") == "repair" and not structured
            else hashlib.sha256(data).hexdigest() in results[2]["content"][0]["text"]
        ),
        "missing edit guard",
    )
    check(
        results[3]["structuredContent"]["text"].strip() == data.decode().strip(),
        "full read unavailable",
    )
    check(
        results[4]["isError"] and (root / "price.py").read_bytes() == data,
        "invalid write",
    )
    check(
        next(r for r in rows if r["id"] == 5)["error"]["code"] == -32602,
        "invalid cursor accepted",
    )
    if not modern:
        check(next(r for r in rows if r["id"] == 6)["error"]["code"] == -32600,
              "a second initialize must not change an active client")
    expected = (6 if env.get("SLOPGATE_PROFILE") == "repair" else 20) if modern else count
    check(len(results[7]["tools"]) == expected, "client settings leaked or changed")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, default=bench.BINARY)
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    if args.out.exists():
        p.error("choose new output")
    exe = args.binary.resolve(strict=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith("SLOPGATE_")}
    profiles = [
        ("opencode", 10, False, {}, False),
        ("OpenCode", 10, False, {}, True),
        ("codex-mcp-client", 10, True, {}, False),
        ("cursor", 10, True, {}, False),
        ("claude-code", 10, True, {}, False),
        ("codex-mcp-client", 10, True, {}, True),
        ("cursor", 10, True, {}, True),
        ("claude-code", 10, True, {}, True),
        ("opencode-plugin", 20, True, {}, False),
        ("", 20, True, {}, False),
        (
            "opencode",
            20,
            True,
            {"SLOPGATE_COMPACT": "0", "SLOPGATE_TEXT_ONLY": "0"},
            False,
        ),
        ("opencode", 6, False, {"SLOPGATE_PROFILE": "repair"}, False),
    ]
    report = {
        "binary_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
        "profiles": [],
        "repairs": [],
        "model_calls": 0,
        "reference_assisted": True,
    }
    for name, n, structured, options, modern in profiles:
        with tempfile.TemporaryDirectory() as tmp:
            probe(Path(tmp), exe, name, n, structured, env | options, modern)
        report["profiles"].append(
            {
                "client": name,
                "tools": n,
                "structured": structured,
                "overrides": options,
                "per_request": modern,
                "discovery_and_resources": True,
                "status": "PASS",
            }
        )
    for name, case in bench.CASES.items():
        with tempfile.TemporaryDirectory() as tmp:
            r = run(Path(tmp), exe, "opencode_auto", case)
        check(
            r["tool_calls"] == 3
            and r["mutants_killed"] == (3 if name == "cache" else 2),
            "weak repair",
        )
        report["repairs"].append(dict(case=name, **r))
    args.out.parent.mkdir(exist_ok=True, parents=True)
    args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
    print(
        len(profiles),
        "negotiation checks and",
        len(report["repairs"]),
        "three-call repairs passed",
    )


if __name__ == "__main__":
    main()
