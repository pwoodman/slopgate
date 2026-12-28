"""Local conformance workers. Counts are separate from model task results."""

import concurrent.futures
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess as sp
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/live"))
import bench


def tool(name):
    found = shutil.which(name)
    if not found and os.name == "nt":
        portable = {
            "helm": "archives/helm/windows-amd64/helm.exe",
            "terraform": "archives/terraform/terraform.exe",
            "runghc": "archives/ghc-9.6.7-x86_64-unknown-mingw32/bin/runghc.exe",
            "sbcl": "archives/lisp/SourceDir/PFiles/Steel Bank Common Lisp/sbcl.exe",
            "elixir": "archives/elixir/bin/elixir.bat",
            "Rscript": "archives/r-runtime/{app}/bin/x64/Rscript.exe",
            "godot": "Godot_v4.5.1-stable_win64_console.exe",
            "dart": "dart-sdk/bin/dart.exe",
            "ruby": "rubyinstaller-3.4.8-1-x64/bin/ruby.exe",
            "zig": "Lib/site-packages/ziglang/zig.exe",
            "pwsh": "ps/pwsh.exe",
        }
        if name in portable:
            binary = ROOT / "target/matrix-env" / portable[name]
            if binary.is_file():
                return str(binary)
        for base in ("C:/Program Files/Git/bin", "C:/Program Files/Git/usr/bin"):
            candidate = Path(base) / (name + ".exe")
            if candidate.is_file():
                return str(candidate)
    return found


def run(root, argv, timeout=45, env=None, input_text=None):
    binary = tool(argv[0])
    if not binary:
        raise FileNotFoundError(argv[0])
    options = {
        k: v
        for k, v in os.environ.items()
        if k.upper()
        in {
            "PATH",
            "PATHEXT",
            "WINDIR",
            "SYSTEMROOT",
            "SYSTEMDRIVE",
            "COMSPEC",
            "TEMP",
            "TMP",
            "HOME",
            "USERPROFILE",
            "RUSTUP_HOME",
            "RUSTUP_TOOLCHAIN",
            "CARGO_HOME",
            "APPDATA",
            "LOCALAPPDATA",
            "PROGRAMFILES",
            "PROGRAMFILES(X86)",
            "JAVA_HOME",
            "GOPATH",
            "GOROOT",
            "DOTNET_ROOT",
            "PROCESSOR_ARCHITECTURE",
            "NUMBER_OF_PROCESSORS",
            "LANG",
        }
    }
    options.update(
        DOTNET_CLI_TELEMETRY_OPTOUT="1",
        DOTNET_NOLOGO="1",
        GOPROXY="off",
        GOTOOLCHAIN="local",
        PYTHONUTF8="1",
        NO_COLOR="1",
        DART_SUPPRESS_ANALYTICS="true",
        **(env or {}),
    )
    if argv[0] == "elixir" and "archives" in binary:
        options["PATH"] = (
            str(ROOT / "target/matrix-env/archives/erlang/erts-17.1.3/bin")
            + os.pathsep
            + options.get("PATH", "")
        )
        options["ERL_FLAGS"] = "+S 2:2"
    child = sp.run(
        [binary, *argv[1:]],
        cwd=root,
        input=input_text,
        timeout=timeout,
        env=options,
        capture_output=True,
        text=True,
        encoding="utf8",
        errors="replace",
    )
    return child


def checked(root, argv, **kw):
    child = run(root, argv, **kw)
    if child.returncode:
        raise RuntimeError(
            f"{argv[0]} exit {child.returncode} {child.stderr[-180:]} {child.stdout[-100:]}"
        )
    return child.stdout.strip()


def replace(root, path, old, new):
    before = bench.call(root, "inspect", path=path)
    edit = bench.call(
        root,
        "patch_exact",
        path=path,
        expected_hash=before["expected_hash"],
        search=old,
        replace=new,
    )
    if hashlib.sha256((root / path).read_bytes()).hexdigest() != edit["after_hash"]:
        raise ValueError("patch hash mismatch")


def verify(condition, reason):
    if not condition:
        raise ValueError(reason)


def attempt(job):
    area, name, worker = job
    start = time.monotonic()
    row = dict(area=area, name=name)
    try:
        with tempfile.TemporaryDirectory(prefix="sg matrix ") as tmp:
            evidence = worker(Path(tmp))
            verify(isinstance(evidence, dict) and evidence, "empty evidence")
            row.update(status="PASS", **evidence)
    except (
        FileNotFoundError,
        ModuleNotFoundError,
        NotImplementedError,
        sp.TimeoutExpired,
    ) as e:
        row.update(status="UNVERIFIED", reason=f"{type(e).__name__} {str(e)[:100]}")
    except Exception as e:
        row.update(status="FAIL", reason=f"{type(e).__name__} {str(e)[:320]}")
    row["seconds"] = round(time.monotonic() - start, 3)
    return row


def execute(jobs, output, workers=3):
    if output.exists():
        raise ValueError("choose a fresh output file")
    fixture = hashlib.sha256()
    folder = Path(__file__).parent
    for path in sorted(
        [
            *folder.glob("*.py"),
            *folder.glob("*.lock.json"),
            folder / "requirements.txt",
            folder / "pg.cjs",
            folder / "postgres/package-lock.json",
            ROOT / "tests/live/bench.py",
            ROOT / "tests/live/cases.py",
        ]
    ):
        fixture.update(
            path.relative_to(ROOT).as_posix().encode()
            + b"\0"
            + hashlib.sha256(path.read_bytes()).digest()
        )
    report = dict(
        schema=2,
        planned=len(jobs),
        complete=False,
        os=platform.system(),
        release=platform.release(),
        architecture=platform.machine(),
        python=platform.python_version(),
        date=time.strftime("%Y-%m-%d"),
        binary_sha256=hashlib.sha256(bench.BINARY.read_bytes()).hexdigest(),
        fixture_sha256=fixture.hexdigest(),
        results=[],
    )
    output.parent.mkdir(parents=True, exist_ok=True)
    with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
        for row in pool.map(attempt, jobs):
            report["results"].append(row)
            print(
                row["area"],
                row["name"],
                row["status"],
                row.get("reason", "")[:100],
                flush=True,
            )
            report["complete"] = len(report["results"]) == len(jobs)
            temp = output.with_suffix(output.suffix + ".tmp")
            temp.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
            temp.replace(output)
    states = {r["status"] for r in report["results"]}
    return 1 if "FAIL" in states else 2 if "UNVERIFIED" in states or not states else 0
