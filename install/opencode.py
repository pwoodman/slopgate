"""Start OpenCode with this SlopGate build for a single session. No config writes."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys


def executable():
    # Search absolute PATH entries individually. Never prefer a project-local shim.
    for part in os.get_exec_path():
        directory = Path(part)
        if not directory.is_absolute():
            continue
        if os.name == "nt":
            for rel in (
                "opencode.exe",
                "node_modules/@opencode/cli/bin/opencode.exe",
                "node_modules/opencode-ai/bin/opencode.exe",
                "opencode.cmd",
            ):
                path = directory / rel
                if path.is_file():
                    return path
        else:
            path = shutil.which("opencode", path=part)
            if path:
                return Path(path)
    raise ValueError("OpenCode CLI was not found on PATH.")


def choose_profile(binary, root, env, force=None):
    profile = force or env.get("SLOPGATE_PROFILE")
    if profile:
        return "repair" if profile == "repair" else "general"
    result = subprocess.run(
        [str(binary), "--root", str(root), "--json", "workflow"],
        env=env,
        capture_output=True,
        timeout=10,
        check=False,
    )
    if result.returncode:
        raise ValueError(
            "Workflow detection failed. Check project policy and directory access."
        )
    profile = json.loads(result.stdout)["profile"]
    if profile not in {"repair", "general", "native"}:
        raise ValueError("Unknown SlopGate workflow")
    return profile


def is_v2(cli):
    result = subprocess.run(
        [str(cli), "--version"], capture_output=True, timeout=10, text=True
    )
    match = re.search(r"\bv?(\d+)\.\d+\.", result.stdout)
    if result.returncode or not match:
        raise ValueError("Could not determine the installed OpenCode version.")
    return int(match[1]) >= 2


def register(config, binary, root, profile, *, v2=False):
    mcp = config.get("mcp", {})
    if not isinstance(mcp, dict) or not isinstance(mcp.get("servers", {}), dict):
        raise ValueError("Cannot merge existing inline OpenCode MCP settings.")
    if "slopgate" in mcp or "slopgate" in mcp.get("servers", {}):
        raise ValueError(
            "An inline SlopGate entry already exists. Launch OpenCode directly."
        )
    if profile == "native":
        return
    here = Path(__file__).resolve().parent
    if v2:
        plugin = (here / "opencode-v2").as_posix()
    else:
        name = "repair.mjs" if profile == "repair" else "slopgate.mjs"
        plugin = (here / name).as_uri()
    plugins = config.setdefault("plugins" if v2 else "plugin", [])
    if not isinstance(plugins, list):
        raise ValueError("Cannot merge inline OpenCode plugins.")
    if plugin not in plugins:
        plugins.append(plugin)
    config["mcp"] = mcp
    servers = mcp.setdefault("servers", {}) if v2 else mcp
    servers["slopgate"] = dict(
        type="local",
        command=[str(binary), "--root", str(root), "serve"],
        environment={"SLOPGATE_PROFILE": profile},
        **({"codemode": False} if v2 else {"enabled": True}),
    )


def check_v2(cli, root, env):
    # In 2.6.6 a cold 'mcp list' can return before local plugins load.
    # Agent discovery waits for the tools, without requesting model output.
    result = subprocess.run(
        [str(cli), "debug", "agents", "--standalone", "--print-logs"],
        cwd=root,
        env=env,
        capture_output=True,
        timeout=45,
    )
    match = re.search(rb'mcp connected" server=slopgate tools=([1-9]\d*)\b', result.stderr)
    if result.returncode or not match:
        raise ValueError("Could not confirm SlopGate tool discovery in OpenCode.")
    print("SlopGate connected with", int(match[1]), "tools")
    return 0


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("project", type=Path, nargs="?")
    p.add_argument("--choose", action="store_true", help="pick a project folder")
    p.add_argument(
        "--check",
        action="store_true",
        help="list MCP connections without running a model",
    )
    profiles = p.add_mutually_exclusive_group()
    profiles.add_argument(
        "--general", action="store_true", help="keep general MCP tools"
    )
    profiles.add_argument(
        "--repair",
        action="store_true",
        help="expose strict Python repair tools without changing command approvals",
    )
    args = p.parse_args()
    here = Path(__file__).resolve().parent
    exe = "slopgate.exe" if os.name == "nt" else "slopgate"
    binary = here / exe
    if not binary.is_file():
        binary = here.parent / "target" / "release" / exe
    if not binary.is_file():
        p.error(
            "Keep the launcher beside the extracted executable or build the release first."
        )
    if args.choose:
        if args.project is not None:
            p.error("specify a project or use --choose")
        try:
            import tkinter
            from tkinter.filedialog import askdirectory

            window = tkinter.Tk()
            window.withdraw()
            selected = askdirectory(
                title="Choose a trusted project for OpenCode", mustexist=True
            )
            window.destroy()
        except (ImportError, RuntimeError) as err:
            p.error(str(err))
        if not selected:
            return 0
        args.project = Path(selected)
    root = (args.project or Path.cwd()).resolve()
    if not root.is_dir():
        p.error("Choose a project directory.")
    try:
        cli = executable()
        if cli.parent.resolve() == root:
            p.error("Use OpenCode installed outside the selected project.")
        config = json.loads(os.environ.get("OPENCODE_CONFIG_CONTENT", "{}"))
        if not isinstance(config, dict):
            p.error("Cannot merge existing inline OpenCode settings.")
        force = "repair" if args.repair else "general" if args.general else None
        profile = choose_profile(binary, root, os.environ, force)
        print("SlopGate workflow", profile, flush=True)
        v2 = is_v2(cli)
        register(config, binary, root, profile, v2=v2)
        env = dict(
            os.environ,
            OPENCODE_CONFIG_CONTENT=json.dumps(config, separators=(",", ":")),
        )
        # The client owns its normal permissions, model choice and interactive UI.
        # A running v2 background service has its own environment.
        command = [str(cli)]
        if args.check and v2:
            if profile == "native":
                print("Native workflow. No SlopGate server injected.")
                return 0
            return check_v2(cli, root, env)
        if args.check:
            command.extend(["mcp", "list"])
        if v2:
            command.append("--standalone")
        return subprocess.call(command, cwd=root, env=env)
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        p.error(str(error))


if __name__ == "__main__":
    sys.exit(main())
