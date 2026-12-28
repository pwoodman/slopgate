"""Check an isolated OpenCode NVIDIA configuration without printing credentials."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "install"))
import opencode
from nvidia_trial import read_nvidia_key, MODEL

PROVIDER_ID = "nvidia-nim-free"
MODEL_ID = "nemotron-super"
REFERENCE = PROVIDER_ID + "/" + MODEL_ID
CONFIG = {
    "model": REFERENCE,
    "providers": {PROVIDER_ID: {
        "name": "NVIDIA NIM (free preview)",
        "env": ["NVIDIA_API_KEY"],
        "package": "@opencode/ai/providers/openai-compatible",
        "settings": {"baseURL": "https://integrate.api.nvidia.com/v1"},
        "models": {MODEL_ID: {
            "name": "Nemotron 3.5 Super VL (NVIDIA free preview)",
            "modelID": MODEL,
            "capabilities": {"tools": True, "input": ["text"], "output": ["text"]},
            "limit": {"context": 262144, "output": 4096},
            "body": {"chat_template_kwargs": {"enable_thinking": False}},
        }},
    }},
}


def main():
    key = read_nvidia_key()
    if not key:
        print("NVIDIA_API_KEY unavailable; no probe made.")
        return 2
    with tempfile.TemporaryDirectory(prefix="sg-nim-config-") as tmp:
        env = dict(os.environ, NVIDIA_API_KEY=key, OPENCODE_CONFIG_CONTENT=json.dumps(CONFIG),
                   OPENCODE_DISABLE_AUTOUPDATE="true", OPENCODE_DISABLE_PROJECT_CONFIG="true",
                   **{"XDG_" + k + "_HOME": str(Path(tmp) / k) for k in ("CACHE", "CONFIG", "DATA", "STATE")})
        command = [str(opencode.executable()), "run", "--standalone", "--format", "json",
                   "--model", REFERENCE, "Reply with the single word READY."]
        try:
            proc = subprocess.run(command, cwd=tmp, env=env, capture_output=True, timeout=90)
        except subprocess.TimeoutExpired:
            print("OpenCode NVIDIA probe timed out.")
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
        steps = [e for e in events if e.get("type") == "step_finish"]
        errors = [str((e.get("error") or {}).get("type", "unknown")) for e in events if e.get("type") == "error"]
        text = " ".join(str(e.get("part", {}).get("text", "")) for e in events if e.get("type") == "text")
        ok = proc.returncode == 0 and bool(steps) and not errors and "READY" in text.upper()
        print(json.dumps({"model": REFERENCE, "status": "PASS" if ok else "UNVERIFIED",
                          "exit": proc.returncode, "steps": len(steps), "errors": errors}))
        return 0 if ok else 2


if __name__ == "__main__":
    raise SystemExit(main())
