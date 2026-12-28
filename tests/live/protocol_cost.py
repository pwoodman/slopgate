"""Compare fixed, reference-assisted client workflows. No model calls. Optional local tokenizer counts."""

import argparse
from pathlib import Path
import hashlib
import json
import os
import random
import re
import subprocess
import tempfile
import threading
import time
import bench


def check(condition, reason):
    if not condition:
        raise ValueError(str(reason)[:380])


def accepted_receipt(text):
    """Parse the final success line, including optional changed-line coverage."""
    match = re.search(
        r'(?:^|\n)PASS [1-9]\d* tests\.(?: Changed lines (\d+)/([1-9]\d*)\.)?'
        r' Accepted receipt=("[^"\s]+")\Z',
        text,
    )
    check(match, text)
    if match[1] is not None:
        check(int(match[1]) <= int(match[2]), text)
    return json.loads(match[3])


def count_payloads(payloads, encoder):
    """Count each field once per exchange. No client wrappers or conversation replay."""

    def compact(value):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))

    def tokens(text):
        return len(encoder.encode_ordinary(text))

    return dict(
        definitions=tokens(compact(payloads[0][1]["tools"])),
        arguments=sum(tokens(compact(args)) for args, _ in payloads[1:]),
        rendered=sum(
            tokens(block["text"])
            for _, reply in payloads[1:]
            for block in reply["content"]
        ),
        structured=sum(
            tokens(compact(reply["structuredContent"]))
            for _, reply in payloads[1:]
            if "structuredContent" in reply
        ),
    )


def run(root, binary, mode, case, encoders=None):
    bench.prepare(root, case)
    before = bench.fingerprint(root)
    module = case.module + ".py"
    suite = bench.COMMAND.split()
    env = {
        k: v
        for k, v in os.environ.items()
        if k not in ("SLOPGATE_COMPACT", "SLOPGATE_PROFILE", "SLOPGATE_TEXT_ONLY")
    }
    automatic = mode == "opencode_auto"
    text_only = automatic or mode.endswith("_text")
    if automatic:
        mode = "batched"
    elif text_only:
        mode = mode.removesuffix("_text")
        env["SLOPGATE_TEXT_ONLY"] = "1"
    if mode == "repair":
        env["SLOPGATE_PROFILE"] = "repair"
    elif mode == "batched" and not automatic:
        env["SLOPGATE_COMPACT"] = "1"
    calls = []
    payloads = []
    started = time.perf_counter()
    with subprocess.Popen(
        [binary, "--root", root, "serve"],
        cwd=root,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    ) as child:
        guard = threading.Timer(75, child.kill)
        guard.start()
        try:
            if automatic:
                init = dict(
                    jsonrpc="2.0",
                    id=0,
                    method="initialize",
                    params=dict(
                        protocolVersion="2025-11-25",
                        capabilities={"roots": {}},
                        clientInfo=dict(name="opencode", version="1.19.6"),
                    ),
                )
                child.stdin.write((json.dumps(init) + "\n").encode())
                child.stdin.flush()
                check(
                    json.loads(child.stdout.readline())["result"]["protocolVersion"]
                    == "2025-11-25",
                    "wrong initialization",
                )
                child.stdin.write(
                    b'{"jsonrpc":"2.0","method":"notifications/initialized"}\n'
                )

            def send(name, **arguments):
                params = {
                    "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}
                }
                if automatic:
                    params = {}
                if name != "tools/list":
                    params.update(name=name, arguments=arguments)
                request = dict(
                    jsonrpc="2.0",
                    id=len(calls) + 1,
                    method="tools/list" if name == "tools/list" else "tools/call",
                    params=params,
                )
                raw = (json.dumps(request, separators=(",", ":")) + "\n").encode()
                child.stdin.write(raw)
                child.stdin.flush()
                received = child.stdout.readline()
                result = json.loads(received)["result"]
                check(not result.get("isError"), result)
                text_bytes = sum(
                    len(row["text"].encode()) for row in result.get("content", [])
                )
                calls.append(
                    dict(
                        name=name,
                        sent=len(raw),
                        received=len(received),
                        text=text_bytes,
                    )
                )
                if encoders:
                    payloads.append((arguments, result))
                if text_only and name != "tools/list":
                    check("structuredContent" not in result, "duplicate content")
                    return result["content"][0]["text"]
                return result if name == "tools/list" else result["structuredContent"]

            catalogue = send("tools/list")
            check(
                not catalogue.get("nextCursor") and len(catalogue["tools"]) > 0,
                "incomplete discovery",
            )
            if automatic:
                check(
                    len(catalogue["tools"]) == 10, "automatic compact discovery failed"
                )
            common = dict(
                title="control",
                requirements=[case.ticket],
                acceptance=["tests pass"],
                scope=[module, bench.TEST],
            )
            if mode == "repair":
                first = send(
                    "begin_task",
                    goal=case.ticket,
                    acceptance="tests pass",
                    source=module,
                    tests=bench.TEST,
                    argv=suite,
                )
            elif mode == "batched":
                first = send("begin_task", **common, read=[module, bench.TEST])
            else:
                send("begin_task", **common)
                first = send("inspect", path=module, also=[bench.TEST])
            if text_only:
                hashes = dict(
                    re.findall(
                        r"(?m)^(.+?):\d+-\d+ expected_hash=([a-f0-9]{64}|v[a-f0-9]{16})$", first
                    )
                )
                check(
                    case.bug in first
                    and bench.EMPTY.strip() in first
                    and len(hashes) == 2,
                    "text missing source or hash",
                )
                prod_hash, test_hash = hashes[module], hashes[bench.TEST]
            else:
                source = first["inspection"] if "inspection" in first else first
                related = source["related"][0]
                check(
                    case.bug in source["text"]
                    and bench.EMPTY.strip() in related["text"],
                    "insufficient source",
                )
                prod_hash, test_hash = source["expected_hash"], related["expected_hash"]
            test = dict(
                path=bench.TEST,
                expected_hash=test_hash,
                search=bench.EMPTY,
                replace=bench.suite(case.regression),
            )
            implementation = dict(
                path=module,
                expected_hash=prod_hash,
                search=case.bug,
                replace=case.fix,
            )
            if text_only:
                extra = {"argv": suite} if mode == "repair" else {"run": suite}
                red = send("patch_exact", **test, **extra)
                check("FAIL exit=1" in red and "AssertionError" in red, red)
                if mode == "batched":
                    extra["verify"] = True
                green_text = send("patch_exact", **implementation, **extra, finish=True)
                receipt = accepted_receipt(green_text)
                elapsed = round(time.perf_counter() - started, 4)
                ledger = json.loads((root / ".slopgate/acceptance.json").read_text())
                check(
                    ledger["status"] == "PASS"
                    and receipt == ledger["evidence"],
                    "unverified acceptance",
                )
                reports = [
                    json.loads(p.read_text())
                    for p in (root / ".slopgate/evidence").glob("*.json")
                ]
                reds = sum(
                    item.startswith("red:")
                    for r in reports
                    if r["kind"] == "test"
                    for item in r["inputs"]
                )
                check(
                    reds == (2 if mode == "repair" else 0), "text-only receipt mismatch"
                )
            else:
                if mode in ("previous", "separate"):
                    send("patch_exact", **test)
                    red = send("run_smart", argv=suite)
                else:
                    extra = {"argv": suite} if mode == "repair" else {"run": suite}
                    red = send("patch_exact", **test, **extra)["run"]
                check(
                    red["exit"] == 1 and "AssertionError" in red["stderr_preview"], red
                )
                if mode in ("previous", "separate"):
                    send("patch_exact", **implementation)
                    green = send("run_smart", argv=suite, verify=True)
                    check(green["status"] == "PASS", green)
                    accepted = send("finish_task")
                else:
                    if mode == "batched":
                        extra["verify"] = True
                    green = send("patch_exact", **implementation, **extra, finish=True)[
                        "run"
                    ]
                    check(green["status"] == "PASS", green)
                    accepted = green["finish"]
                check(
                    accepted["status"] == "PASS" and green["test_passed"] > 0, accepted
                )
                if mode == "repair":
                    check(green["reproductions"] == 2, "missing independent replay")
                reds = green.get("reproductions", 0)
                elapsed = round(time.perf_counter() - started, 4)
        finally:
            guard.cancel()
            child.stdin.close()
            try:
                child.wait(timeout=8)
            except subprocess.TimeoutExpired:
                child.kill()
                raise
    report = bench.assess(root, case, before)
    check(report["quality_pass"], report)
    return dict(
        status="PASS",
        seconds=elapsed,
        discovery_response=calls[0]["received"],
        tool_calls=len(calls) - 1,
        tool_text=sum(c["text"] for c in calls),
        tool_response=sum(c["received"] for c in calls[1:]),
        request_bytes=sum(c["sent"] for c in calls[1:]),
        calls=calls,
        mutants_killed=report["killed"],
        strict_reproductions=reds,
        **(
            {
                "tokens": {
                    key: count_payloads(payloads, enc) for key, enc in encoders.items()
                }
            }
            if encoders
            else {}
        ),
    )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, default=bench.BINARY)
    p.add_argument("--previous", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--repeat", type=int, default=1)
    p.add_argument(
        "--count-tokens",
        action="store_true",
        help="use tiktoken on local fields, may download vocabulary on first use",
    )
    args = p.parse_args()
    if args.out.exists() or args.repeat < 1:
        p.error("use fresh output and at least one repetition")
    modes = ["previous", "separate", "batched", "repair", "batched_text", "repair_text"]
    rng = random.Random(8675309)
    rows = []
    data = dict(
        reference_assisted=True,
        model_calls=0,
        binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        previous_sha256=hashlib.sha256(args.previous.read_bytes()).hexdigest(),
        planned=args.repeat * len(modes) * len(bench.CASES),
        results=rows,
    )
    encoders = None
    if args.count_tokens:
        import tiktoken

        encoders = {
            name: tiktoken.get_encoding(name) for name in ("cl100k_base", "o200k_base")
        }
        data["tokenizer"] = "tiktoken " + tiktoken.__version__
    for i in range(args.repeat):
        for name, case in bench.CASES.items():
            rng.shuffle(modes)
            for mode in modes:
                binary = args.previous if mode == "previous" else args.binary
                try:
                    with tempfile.TemporaryDirectory() as tmp:
                        result = run(
                            Path(tmp), binary.resolve(strict=True), mode, case, encoders
                        )
                except Exception as e:
                    result = dict(
                        status="FAIL", reason=f"{type(e).__name__} {str(e)[:400]}"
                    )
                rows.append(dict(case=name, mode=mode, iteration=i, **result))
                print(
                    name,
                    mode,
                    result["status"],
                    result.get("reason", "")[:100],
                    flush=True,
                )
                args.out.write_text(json.dumps(data, indent=2) + "\n", encoding="utf8")
    return int(any(r["status"] != "PASS" for r in rows))


if __name__ == "__main__":
    raise SystemExit(main())
