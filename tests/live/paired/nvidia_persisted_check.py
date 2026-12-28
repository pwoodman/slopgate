"""Verify OpenCode's persisted default and MCP connection without printing secrets."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "install"))
import opencode
from nvidia_trial import read_nvidia_key


def main():
    key = read_nvidia_key()
    if not key:
        print("NVIDIA_API_KEY unavailable")
        return 2
    with tempfile.TemporaryDirectory(prefix="sg-nvidia-persisted-") as root:
        env = {k: v for k, v in os.environ.items() if k not in ("OPENCODE_CONFIG_CONTENT", "OPENCODE_CONFIG")}
        env.update(NVIDIA_API_KEY=key, OPENCODE_DISABLE_AUTOUPDATE="true", OPENCODE_DISABLE_PROJECT_CONFIG="true")
        command = [str(opencode.executable()), "run", "--standalone", "--format", "json", "--print-logs",
                   "Reply with the single word READY."]
        try:
            proc = subprocess.run(command, cwd=root, env=env, capture_output=True, timeout=90)
        except subprocess.TimeoutExpired:
            print("Persisted OpenCode check timed out")
            return 2
        finally:
            env.pop("NVIDIA_API_KEY", None)
            key = ""
        events = []
        for line in proc.stdout.splitlines():
            try:
                events.append(json.loads(line))
            except ValueError:
                continue
        errors = [str((e.get("error") or {}).get("type", "unknown")) for e in events if e.get("type") == "error"]
        text = " ".join(str(e.get("part", {}).get("text", "")) for e in events if e.get("type") == "text")
        connected = bool(re.search(rb'mcp connected" server=slopgate tools=[1-9]', proc.stderr))
        ok = proc.returncode == 0 and not errors and connected and "READY" in text.upper()
        print(json.dumps({"status": "PASS" if ok else "UNVERIFIED", "mcp_connected": connected,
                          "exit": proc.returncode, "errors": errors}))
        return 0 if ok else 2


if __name__ == "__main__":
    raise SystemExit(main())
