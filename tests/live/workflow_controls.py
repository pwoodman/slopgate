"""Execute and independently grade the complete three-call workflow on all four tickets."""

import argparse
from pathlib import Path
import sys
import tempfile
import time
import json
import hashlib
import os
import bench


def control(root, case):
    bench.prepare(root, case)
    before = bench.fingerprint(root)
    module = case.module + ".py"
    argv = bench.COMMAND.split()
    calls = []

    def step(tool, **kwargs):
        req = dict(
            jsonrpc="2.0",
            id=len(calls) + 1,
            method="tools/call",
            params=dict(
                name=tool,
                arguments=kwargs,
                _meta={"io.modelcontextprotocol/protocolVersion": "2026-07-28"},
            ),
        )
        start = time.monotonic()
        proc = bench.sp.run(
            [bench.BINARY, "--root", root, "serve"],
            input=(json.dumps(req) + "\n").encode(),
            cwd=root,
            capture_output=True,
            check=True,
            timeout=40,
        )
        reply = json.loads(proc.stdout)["result"]
        body = reply["structuredContent"]
        if reply["isError"]:
            raise ValueError(str(body)[:240])
        calls.append(
            dict(
                tool=tool,
                seconds=round(time.monotonic() - start, 3),
                wire_bytes=len(proc.stdout),
                text_bytes=len(reply["content"][0]["text"].encode()),
            )
        )
        return body

    flat = os.environ.get("SLOPGATE_PROFILE") == "repair"
    if flat:
        first = step(
            "begin_task",
            goal=case.ticket,
            acceptance="tests pass",
            source=module,
            tests=bench.TEST,
            argv=argv,
        )
    else:
        first = step(
            "begin_task",
            title="control",
            requirements=[case.ticket],
            acceptance=["tests pass"],
            scope=[module, bench.TEST],
            read=[module, bench.TEST],
            strict_repair=True,
            required_suites=[argv],
        )
    source = first["inspection"]
    red = step(
        "patch_exact",
        path=bench.TEST,
        expected_hash=source["related"][0]["expected_hash"],
        search=bench.EMPTY,
        replace=bench.suite(case.regression),
        **({"argv": argv} if flat else {"run": argv}),
    )
    if (
        red["status"] != "FAIL"
        or red["run"]["exit"] != 1
        or "AssertionError" not in red["run"]["stderr_preview"]
    ):
        raise ValueError("expected red assertion " + str(red)[:450])
    green = step(
        "patch_exact",
        path=module,
        search=case.bug,
        replace=case.fix,
        expected_hash=source["expected_hash"],
        finish=True,
        **({"argv": argv} if flat else {"run": argv, "verify": True}),
    )
    if (
        green["status"] != "PASS"
        or green["run"]["reproductions"] != 2
        or green["run"]["finish"]["status"] != "PASS"
    ):
        raise ValueError("expected verified acceptance " + str(green)[:800])
    grade = bench.assess(root, case, before)
    if not grade["quality_pass"]:
        raise ValueError(str(grade))
    return dict(status="PASS", calls=calls, **grade)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, default=bench.BINARY)
    p.add_argument("--repair-profile", action="store_true")
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    if args.out.exists():
        p.error("choose a fresh output path")
    bench.BINARY = args.binary.resolve(strict=True)
    if args.repair_profile:
        os.environ["SLOPGATE_PROFILE"] = "repair"
    results = []
    for name, case in bench.CASES.items():
        with tempfile.TemporaryDirectory() as tmp:
            try:
                row = control(Path(tmp), case)
            except (ValueError, RuntimeError, KeyError) as e:
                row = dict(status="FAIL", reason=str(e)[:900])
            results.append(dict(case=name, **row))
            print(name, row["status"], row.get("reason", "")[:320], flush=True)
    args.out.write_text(
        json.dumps(
            dict(
                results=results,
                repair_profile=args.repair_profile,
                binary_sha256=hashlib.sha256(bench.BINARY.read_bytes()).hexdigest(),
            ),
            indent=2,
        )
        + "\n"
    )
    return int(any(r["status"] != "PASS" for r in results))


if __name__ == "__main__":
    sys.exit(main())
