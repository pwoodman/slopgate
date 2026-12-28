"""Noninteractive shell interoperability. No terminal emulator or WSL claims."""

import os
from functools import partial
from core import checked, run, verify, tool, bench


def match_responses(frames, expected):
    """Match asynchronous JSON-RPC responses by ID, rejecting missing or duplicate IDs."""
    if len(frames) != len(expected) or any(not isinstance(f, dict) for f in frames):
        raise ValueError("incorrect response count")
    ids = [f.get("id") for f in frames]
    if any(type(i) is not int for i in ids) or len(set(ids)) != len(ids) or set(ids) != expected:
        raise ValueError("incorrect or duplicate response IDs")
    return {f["id"]: f for f in frames}


# Invoke the actual compiled server from each shell, using a literal argv and a spaced path.
def exercise(root, name):
    if not tool(name):
        raise FileNotFoundError(name)
    repo = root / "work & data"
    repo.mkdir()
    (repo / "notes.txt").write_bytes(b"alpha\r\nbeta\r\n")
    target = str(bench.BINARY)
    if name in ("pwsh", "powershell"):
        command = [
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "& $env:BIN --root 'work & data' serve; exit $LASTEXITCODE",
        ]
        version = checked(
            root,
            [name, "-NoProfile", "-Command", "$PSVersionTable.PSVersion.ToString()"],
        )
        fail = [
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::Error.WriteLine('marker');exit 13",
        ]
    elif name == "cmd":
        (root / "serve.cmd").write_text(
            '@echo off\n"%BIN%" --root "work & data" serve\nexit /b %errorlevel%\n'
        )
        command = ["/d", "/v:off", "/c", "serve.cmd"]
        version = checked(root, [name, "/d", "/c", "ver"])
        fail = ["/d", "/c", "echo marker 1>&2 & exit /b 13"]
    else:
        if os.name == "nt":
            target = target.replace("\\", "/")
        command = ["-c", """exec "$BIN" --root 'work & data' serve"""]
        version = run(root, [name, "--version"]).stdout.splitlines()
        version = version[0] if version else "unknown"
        fail = ["-c", "echo marker >&2; exit 13"]
    import json

    def frame(i, tool_name, **args):
        return (
            json.dumps(
                {
                    "jsonrpc": "2.0",
                    "id": i,
                    "method": "tools/call",
                    "params": {
                        "_meta": {
                            "io.modelcontextprotocol/protocolVersion": "2026-07-28"
                        },
                        "name": tool_name,
                        "arguments": args,
                    },
                }
            )
            + "\n"
        )

    req = frame(1, "inspect", path="notes.txt") + frame(2, "inspect", path="../outside")
    response = checked(root, [name, *command], input_text=req, env={"BIN": target})
    frames = match_responses([json.loads(line) for line in response.splitlines()], {1, 2})
    verify(
        len(frames) == 2
        and frames[1]["result"]["structuredContent"]["text"] == "alpha\nbeta",
        "invalid CRLF/stdio response",
    )
    verify(frames[2]["result"]["isError"], "parent escape accepted")
    status = run(root, [name, *fail])
    verify(
        status.returncode == 13 and "marker" in status.stderr, "exit or stderr was lost"
    )
    return dict(
        version=version[:100],
        frames=len(frames),
        exit=status.returncode,
        mode="headless",
    )


def pseudoterminal(root):
    import sys

    # Isolate terminal APIs in a bounded helper so a missing EOF cannot hang the suite.
    helper = root / "terminal.py"
    helper.write_text("""import os,sys
if os.name=='nt':
    from winpty import PtyProcess,Backend
    child=PtyProcess.spawn([sys.argv[1],"--help"],cwd=os.getcwd(),dimensions=(30,100),backend=Backend.ConPTY)
    try:
        data=""
        while len(data)<32768:
            try: part=child.read(2048)
            except EOFError: break
            if not part: break
            data+=part
        if "Usage" not in data or "serve" not in data: raise ValueError("missing terminal CLI text")
        print("ConPTY")
    finally:
        child.close()
else:
    import pty
    import subprocess
    import errno
    master,slave=pty.openpty()
    try:
        with subprocess.Popen([sys.argv[1],"--help"],stdin=slave,stdout=slave,stderr=slave) as child:
            os.close(slave)
            data=b""
            while len(data)<32768:
                try: part=os.read(master,2048)
                except OSError as e:
                    if e.errno==errno.EIO: break
                    raise
                if not part: break
                data+=part
            if child.wait()!=0 or b"Usage" not in data or b"serve" not in data: raise ValueError("PTY help failed")
            print("PTY")
    finally:
        os.close(master)
""")
    if os.name == "nt":
        import winpty  # noqa: F401 - mark missing backend unverified
    output = checked(
        root, [sys.executable, "-I", str(helper), str(bench.BINARY)], timeout=12
    )
    verify(output in ("ConPTY", "PTY"), "wrong terminal backend")
    return dict(backend=output, interactive_host_verified=False)


def roundtrip(root, name):
    """Pass difficult fixed arguments to a real child. Never interpolate project input."""
    import sys
    import json
    from pathlib import Path

    if not tool(name):
        raise FileNotFoundError(name)
    helper = root / "roundtrip.py"
    helper.write_text(
        "import os,sys,json\nprint(json.dumps([os.getcwd(),sys.argv[1:]]))\nprint('child-marker',file=sys.stderr)\nsys.exit(23)\n"
    )
    args = [
        "two words",
        'a"b',
        "$HOME",
        "50%",
        "a|b",
        "x;y",
        "*.py",
        "\U0001f9ea",
        "",
        "--leading",
        "first\nsecond",
    ]
    probe = sys.executable
    if name == "cmd":
        # A literal newline terminates a cmd statement. Keep it out of this profile.
        args.pop()
        args.append(args.pop(1))
        (root / "arguments.cmd").write_text(
            '@echo off\nsetlocal DisableDelayedExpansion\n"%PROBE%" -I roundtrip.py "two words" "$HOME" "50%%" "a|b" "x;y" "*.py" "%EMOJI%" "" "--leading" "a\\"b"\nexit /b %errorlevel%\n'
        )
        invoke = ["/d", "/v:off", "/c", "arguments.cmd"]
    elif name in ("pwsh", "powershell"):
        script = root / "arguments.ps1"
        script.write_bytes(
            (
                "$ErrorActionPreference = 'Stop'\n"
                + "if ($PSVersionTable.PSVersion -ge [version]'7.3') { $PSNativeCommandArgumentPassing = 'Standard' }\n"
                + "if ($PSVersionTable.PSVersion -lt [version]'7.3') { $quoted='a\\\"b'; $blank='\"\"' } else { $quoted='a\"b'; $blank='' }\n"
                + "& $env:PROBE -I roundtrip.py 'two words' $quoted '$HOME' '50%' 'a|b' 'x;y' '*.py' $env:EMOJI $blank '--leading' \"first\140nsecond\"\nexit $LASTEXITCODE\n"
            ).encode("utf-8-sig")
        )
        invoke = ["-NoProfile", "-NonInteractive", "-File", str(script)]
    else:
        if os.name == "nt":
            probe = probe.replace("\\", "/")
        invoke = [
            "-c",
            "exec \"$PROBE\" -I roundtrip.py 'two words' 'a\"b' '$HOME' '50%' 'a|b' 'x;y' '*.py' \"$EMOJI\" '' '--leading' 'first\nsecond'",
        ]
    child = run(root, [name, *invoke], env={"PROBE": probe, "EMOJI": "\U0001f9ea"})
    verify(
        child.returncode == 23 and child.stderr.strip() == "child-marker",
        f"lost exit or stderr {child.returncode} {child.stderr[:100]}",
    )
    cwd, observed = json.loads(child.stdout)
    verify(
        Path(cwd).samefile(root) and observed == args, f"argument mismatch {observed!r}"
    )
    return dict(
        arguments=len(args),
        newline=name != "cmd",
        cwd=True,
        exit=child.returncode,
        stderr=True,
    )


def jobs():
    names = ["bash", "sh", "dash", "zsh", "fish", "pwsh"]
    if os.name == "nt":
        names += ["powershell", "cmd"]
    return (
        [("argv", n, partial(roundtrip, name=n)) for n in names]
        + [("shell", n, partial(exercise, name=n)) for n in names]
        + [("terminal", "pty", pseudoterminal)]
    )
