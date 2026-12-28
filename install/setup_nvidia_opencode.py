"""Install the current SlopGate and configure OpenCode for NVIDIA's free preview.

Reads NVIDIA_API_KEY from the Windows user environment and passes it only to
OpenCode's environment. Does not write the key to config or print it.
"""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests/live/paired"))
from nvidia_trial import read_nvidia_key
from nvidia_opencode_probe import CONFIG, REFERENCE
import opencode


def sha(data):
    return hashlib.sha256(data).hexdigest()


def source_files():
    files = {"slopgate.exe": ROOT / "target/release/slopgate.exe"}
    for name in ("slopgate.mjs", "repair.mjs", "repair-base.mjs", "repair-recovery.mjs", "loop.mjs"):
        files[name] = ROOT / "install" / name
    for file in sorted((ROOT / "install/opencode-v2").glob("*.js")):
        files["opencode-v2/" + file.name] = file
    return files


def stage_install(root, files):
    checksums = {name: sha(file.read_bytes()) for name, file in files.items()}
    label = checksums["slopgate.exe"][:12] + "-" + sha(json.dumps(checksums, sort_keys=True).encode())[:12]
    dest = root / label
    if not dest.exists():
        dest.mkdir(parents=True)
        for name, source in files.items():
            target = dest / name
            target.parent.mkdir(parents=True, exist_ok=True)
            with source.open("rb") as reader, target.open("xb") as writer:
                shutil.copyfileobj(reader, writer)
    for name, expected in checksums.items():
        file = dest / name
        if not file.is_file() or sha(file.read_bytes()) != expected:
            raise RuntimeError("staged installation digest mismatch")
    return dest, checksums


def merge_config(original, dest, install_root):
    data = json.loads(json.dumps(original))
    providers = data.setdefault("providers", {})
    provider_id = next(iter(CONFIG["providers"]))
    if provider_id in providers and providers[provider_id] != CONFIG["providers"][provider_id]:
        raise ValueError("existing NVIDIA provider entry differs; preserve it and resolve manually")
    providers[provider_id] = CONFIG["providers"][provider_id]
    data["model"] = REFERENCE
    agents = data.setdefault("agents", {})
    title = agents.setdefault("title", {})
    title["model"] = REFERENCE
    servers = data.setdefault("mcp", {}).setdefault("servers", {})
    server = servers.setdefault("slopgate", {})
    server.update(type="local", command=[str(dest / "slopgate.exe"), "serve"], codemode=False)
    plugins = data.setdefault("plugins", [])
    if not isinstance(plugins, list):
        raise ValueError("plugins must be a list")
    def is_old_slopgate_plugin(item):
        if not isinstance(item, str):
            return False
        path = Path(item)
        try:
            return path.name == "opencode-v2" and path.parent.parent.resolve() == install_root.resolve()
        except OSError:
            return False
    data["plugins"] = [item for item in plugins if not is_old_slopgate_plugin(item)] + [(dest / "opencode-v2").as_posix()]
    return data


def validate(candidate, key):
    with tempfile.TemporaryDirectory(prefix="sg-nvidia-setup-") as tmp:
        env = dict(os.environ, NVIDIA_API_KEY=key, OPENCODE_CONFIG_CONTENT=json.dumps(candidate),
                   OPENCODE_DISABLE_AUTOUPDATE="true", OPENCODE_DISABLE_PROJECT_CONFIG="true",
                   **{"XDG_" + k + "_HOME": str(Path(tmp) / k) for k in ("CACHE", "CONFIG", "DATA", "STATE")})
        cli = str(opencode.executable())
        try:
            discovery = subprocess.run([cli, "debug", "agents", "--standalone", "--print-logs"],
                cwd=tmp, env=env, capture_output=True, timeout=60)
            if discovery.returncode or b'mcp connected" server=slopgate tools=' not in discovery.stderr:
                raise RuntimeError("OpenCode could not confirm the staged MCP connection")
            probe = subprocess.run([cli, "run", "--standalone", "--format", "json", "--model", REFERENCE,
                "Reply with the single word READY."], cwd=tmp, env=env, capture_output=True, timeout=90)
            events = []
            for line in probe.stdout.splitlines():
                try:
                    events.append(json.loads(line))
                except ValueError:
                    pass
            text = " ".join(str(e.get("part", {}).get("text", "")) for e in events if e.get("type") == "text")
            if probe.returncode or any(e.get("type") == "error" for e in events) or "READY" not in text.upper():
                raise RuntimeError("OpenCode could not complete the NVIDIA model probe")
        finally:
            env.pop("NVIDIA_API_KEY", None)


def main():
    if os.name != "nt":
        raise RuntimeError("This setup targets Windows user configuration")
    key = read_nvidia_key()
    if not key:
        raise RuntimeError("NVIDIA_API_KEY is not set in the Windows user environment")
    path = Path.home() / ".config/opencode/opencode.jsonc"
    original_raw = path.read_bytes()
    original = json.loads(original_raw)
    install_root = Path(os.environ["LOCALAPPDATA"]) / "slopgate"
    dest, checksums = stage_install(install_root, source_files())
    candidate = merge_config(original, dest, install_root)
    validate(candidate, key)
    key = ""
    if path.read_bytes() != original_raw:
        raise RuntimeError("OpenCode config changed while validation ran; nothing replaced")
    backup = path.with_name(path.name + ".bak-nvidia-" + time.strftime("%Y%m%d-%H%M%S"))
    with backup.open("xb") as f:
        f.write(original_raw)
    with tempfile.NamedTemporaryFile("w", encoding="utf8", dir=path.parent, delete=False, suffix=".tmp") as tmp:
        json.dump(candidate, tmp, indent=2, ensure_ascii=False)
        tmp.write("\n")
        tmp.flush()
        os.fsync(tmp.fileno())
        staged = Path(tmp.name)
    try:
        os.replace(staged, path)
    finally:
        staged.unlink(missing_ok=True)
    print(json.dumps({"status": "PASS", "model": REFERENCE, "installation": str(dest),
                      "binary_sha256": checksums["slopgate.exe"], "config": str(path), "backup": str(backup)}))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
        print("Setup stopped:", str(error)[:300], file=sys.stderr)
        raise SystemExit(2)
