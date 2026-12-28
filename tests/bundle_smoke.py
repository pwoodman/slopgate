"""Check the exact private Windows archive using a clean, space-containing directory."""

from pathlib import Path
import hashlib
import json
import os
import subprocess
import tempfile
import zipfile
import argparse


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def smoke(path):
    external = path.with_suffix(".zip.sha256").read_text().strip().split("  ")
    require(external == [sha(path.read_bytes()), path.name], "archive digest")
    with tempfile.TemporaryDirectory(prefix="SlopGate archive smoke ") as tmp:
        base = Path(tmp)
        project = base / "test project"
        project.mkdir()
        with zipfile.ZipFile(path) as z:
            names = z.namelist()
            sums = {
                p: h
                for h, p in (
                    line.split("  ", 1)
                    for line in z.read("SHA256SUMS").decode().splitlines()
                )
            }
            require(
                len(names) == len(set(names))
                and set(names) == set(sums) | {"SHA256SUMS"},
                "missing or duplicate members",
            )
            for name, expected in sums.items():
                require(sha(z.read(name)) == expected, "wrong archive member " + name)
            exe = base / "slopgate.exe"
            exe.write_bytes(z.read("slopgate.exe"))
            ledgers = [p for p in names if p.startswith("docs/benchmarks/") and p.endswith("/ledger.json")]
            require(len(ledgers) == 1, "expected one candidate ledger")
            prefix = ledgers[0].removesuffix("ledger.json")
            ledger = json.loads(z.read(ledgers[0]))
            if prefix.endswith("/rc2/"):
                for name in ("scoped_run.py", "opencode-v2/index.js", "opencode-v2/scoped.js", "opencode-v2/state.js"):
                    require(sums[name] == ledger["launcher_sha256"][name], "client mismatch " + name)
                for name, digest in ledger["launcher_sha256"].items():
                    if name in sums:
                        require(sums[name] == digest, "launcher mismatch " + name)
            require(sha(exe.read_bytes()) == ledger["binary_sha256"], "ledger mismatch")
            for name, digest in ledger["artifacts"].items():
                require(
                    sums[prefix + name] == digest,
                    "evidence digest mismatch",
                )
        env = {k: v for k, v in os.environ.items() if not k.startswith("SLOPGATE_")}
        argv = [str(exe), "--root", str(project)]
        report = json.loads(
            subprocess.check_output(
                [*argv, "--json", "self-test"], cwd=base, env=env, timeout=20
            )
        )
        require(report["status"] == "PASS", "extracted executable failed")
        for profile, expected in [
            ({}, 20),
            ({"SLOPGATE_COMPACT": "1"}, 10),
            ({"SLOPGATE_PROFILE": "repair"}, 6),
        ]:
            request = dict(
                jsonrpc="2.0",
                id=1,
                method="tools/list",
                params={
                    "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}
                },
            )
            raw = subprocess.check_output(
                [*argv, "serve"],
                input=(json.dumps(request) + "\n").encode(),
                env=env | profile,
                cwd=base,
                timeout=12,
            )
            tools = json.loads(raw)["result"]["tools"]
            require(
                len({t["name"] for t in tools}) == len(tools) == expected,
                "catalogue mismatch",
            )
        print(
            json.dumps(
                dict(
                    status="PASS",
                    members=len(names),
                    archive_sha256=external[0],
                    binary_sha256=ledger["binary_sha256"],
                    discovery=[20, 10, 6],
                )
            )
        )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("archive", type=Path)
    smoke(p.parse_args().archive)
