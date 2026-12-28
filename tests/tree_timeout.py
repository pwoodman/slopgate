"""Observe two live descendants, then confirm a real MCP timeout stops both."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import ctypes
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target/release" / ("slopgate.exe" if os.name == "nt" else "slopgate")
LEAF = """import os,time,pathlib
pathlib.Path("leaf.tmp").write_text(str(os.getpid()))
os.replace("leaf.tmp","leaf.pid")
time.sleep(30)
"""
PARENT = f"""import os,pathlib,subprocess,sys,time
pathlib.Path("parent.tmp").write_text(str(os.getpid()))
os.replace("parent.tmp","parent.pid")
child=subprocess.Popen([sys.executable,"-I","-c",{LEAF!r}])
time.sleep(30)
"""


def alive(pid):
    if os.name == "nt":
        from ctypes import wintypes as wt

        api = ctypes.WinDLL("kernel32", use_last_error=True)
        api.OpenProcess.argtypes = [wt.DWORD, wt.BOOL, wt.DWORD]
        api.OpenProcess.restype = wt.HANDLE
        api.WaitForSingleObject.argtypes = [wt.HANDLE, wt.DWORD]
        api.WaitForSingleObject.restype = wt.DWORD
        api.CloseHandle.argtypes = [wt.HANDLE]
        handle = api.OpenProcess(0x100000, False, pid)
        if not handle:
            if ctypes.get_last_error() == 87:
                return False
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            result = api.WaitForSingleObject(handle, 0)
            if result not in (0, 258):
                raise ctypes.WinError(ctypes.get_last_error())
            return result == 258
        finally:
            api.CloseHandle(handle)
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False


def attempt(binary, root):
    env = {k: v for k, v in os.environ.items() if not k.startswith("SLOPGATE_")}
    req = dict(
        jsonrpc="2.0",
        id=1,
        method="tools/call",
        params=dict(
            name="run_smart",
            arguments=dict(
                argv=["python", "-I", "-c", PARENT], timeout_ms=3000, full=True
            ),
            _meta={"io.modelcontextprotocol/protocolVersion": "2026-07-28"},
        ),
    )
    started = time.monotonic()
    with ThreadPoolExecutor(max_workers=1) as pool:
        future = pool.submit(
            subprocess.run,
            [binary, "--root", root, "serve"],
            cwd=root,
            env=env,
            input=(json.dumps(req) + "\n").encode(),
            capture_output=True,
            timeout=15,
            check=True,
        )
        while not (root / "leaf.pid").exists() and not future.done():
            time.sleep(0.01)
        if not (root / "leaf.pid").exists():
            raise ValueError("missing live child record")
        pids = [int((root / n).read_text()) for n in ("parent.pid", "leaf.pid")]
        if len(set(pids)) != 2 or min(pids) <= 1 or not all(map(alive, pids)):
            raise ValueError("two live processes required")
        ready = round((time.monotonic() - started) * 1000)
        response = json.loads(future.result().stdout)
    receipt = response["result"]["structuredContent"]
    if (
        receipt["status"] != "UNVERIFIED"
        or receipt["timed_out"] is not True
        or receipt["cancelled"] is not False
        or receipt["duration_ms"] < 3000
    ):
        raise ValueError("timeout was not recorded")
    isolation = "job_object" if os.name == "nt" else "process_group"
    if receipt["isolation"] != isolation:
        raise ValueError("missing process isolation")
    deadline = time.monotonic() + 2
    while any(map(alive, pids)) and time.monotonic() < deadline:
        time.sleep(0.025)
    if any(map(alive, pids)):
        raise ValueError("surviving descendant")
    return dict(
        status="PASS",
        observed_alive=2,
        observed_stopped=2,
        ready_ms=ready,
        timeout_ms=3000,
        duration_ms=receipt["duration_ms"],
        isolation=isolation,
    )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, default=BIN)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--repeat", type=int, default=3)
    args = p.parse_args()
    if args.out.exists() or not 1 <= args.repeat <= 10:
        p.error("use a fresh file and one to ten attempts")
    exe = args.binary.resolve(strict=True)
    args.out.parent.mkdir(exist_ok=True, parents=True)
    rows = []
    report = dict(
        binary_sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
        planned=args.repeat,
        results=rows,
    )
    for i in range(args.repeat):
        try:
            with tempfile.TemporaryDirectory(
                prefix="sg-tree-", dir=ROOT / "target"
            ) as tmp:
                row = attempt(exe, Path(tmp))
        except (OSError, KeyError, ValueError, subprocess.SubprocessError) as e:
            row = dict(
                status="FAIL",
                reason=type(e).__name__
                if isinstance(e, subprocess.SubprocessError)
                else str(e)[:90],
            )
        print(i + 1, row, flush=True)
        rows.append(row)
        args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
    return int(any(r["status"] != "PASS" for r in rows))


if __name__ == "__main__":
    raise SystemExit(main())
