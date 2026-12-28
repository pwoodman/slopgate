"""Test release install, upgrade, registration and uninstall inside a private workspace."""

import hashlib
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile
import sys

ROOT = Path(__file__).resolve().parents[1]


def verify(condition, message):
    if not condition:
        raise RuntimeError(message)


def main():
    windows = os.name == "nt"
    exe = "slopgate" + (".exe" if windows else "")
    source = ROOT / "target/release" / exe
    digest = hashlib.sha256(source.read_bytes()).hexdigest()
    with tempfile.TemporaryDirectory(
        dir=ROOT / "target", prefix="install check "
    ) as tmp:
        workspace = Path(tmp)
        project = workspace / "project"
        project.mkdir()
        dest = workspace / ".local/bin" / exe
        cfg = project / "opencode.json"
        unrelated = {"mcp": {"other": {"command": ["keep"]}}, "key": True}
        cfg.write_text(json.dumps(unrelated))
        env = dict(os.environ, HOME=tmp)

        def invoke(*flags, fail=False):
            if windows:
                argv = [
                    "powershell.exe",
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-File",
                    str(ROOT / "install/install.ps1"),
                    "-NoPath",
                    "-Destination",
                    str(dest.parent),
                    "-Project",
                    str(project),
                    "-HostName",
                    "opencode",
                    *flags,
                ]
            else:
                argv = [
                    "sh",
                    str(ROOT / "install/install.sh"),
                    "--host",
                    "opencode",
                    *[
                        {"-DryRun": "--dry-run", "-Uninstall": "--uninstall"}[f]
                        for f in flags
                    ],
                ]
            result = sp.run(argv, cwd=project, env=env, capture_output=True, timeout=40)
            if (result.returncode != 0) != fail:
                raise RuntimeError(
                    f"installer returned {result.returncode} {result.stderr.decode(errors='replace')[-340:]}"
                )

        invoke("-DryRun")
        verify(
            not dest.exists() and json.loads(cfg.read_text()) == unrelated,
            "dry run changed state",
        )
        invoke()
        verify(
            hashlib.sha256(dest.read_bytes()).hexdigest() == digest,
            "wrong release installed",
        )
        registered = json.loads(cfg.read_text())
        command = registered["mcp"]["slopgate"]["command"]
        verify(
            Path(command[0]).samefile(dest) and command[1:] == ["serve"],
            "wrong executable registered",
        )
        with sp.Popen(
            command, cwd=project, stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.PIPE
        ) as running:
            try:
                if windows:
                    invoke(fail=True)
                else:
                    invoke()
                verify(running.poll() is None, "active client was stopped")
                output, _ = running.communicate(
                    b'{"jsonrpc":"2.0","method":"ping","id":3}\n', timeout=8
                )
                verify(json.loads(output).get("id") == 3, "active client lost stdio")
            finally:
                if running.poll() is None:
                    running.kill()
        invoke()
        verify(
            json.loads(cfg.read_text()) == registered,
            "upgrade changed client configuration",
        )
        backups = list(
            dest.parent.glob("previous-*.exe" if windows else "slopgate.previous.*")
        )
        verify(
            backups
            and all(
                hashlib.sha256(f.read_bytes()).hexdigest() == digest for f in backups
            ),
            "missing upgrade backup",
        )
        invoke("-Uninstall")
        verify(
            not dest.exists() and json.loads(cfg.read_text()) == unrelated,
            "uninstall removed user configuration",
        )
        print(
            json.dumps(
                dict(
                    binary_sha256=digest,
                    platform=sys.platform,
                    active_client_preserved=True,
                    checks=7,
                    status="PASS",
                )
            )
        )


if __name__ == "__main__":
    main()
