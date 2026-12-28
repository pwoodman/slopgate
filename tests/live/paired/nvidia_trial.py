"""Paired NVIDIA-hosted NIM trial using synthetic fixtures and a WASI grader.

NVIDIA_API_KEY is read only from the process environment. A loopback forwarding
proxy keeps it out of OpenCode's inline configuration. The proxy accepts only
the configured model and sends all inference to NVIDIA's HTTPS endpoint; no
model runs locally. Do not run against private or untrusted projects.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import secrets
import sys
import threading
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = Path(__file__).resolve().parents[3]
BASE = ROOT / "target/repair-20261223-2344"
sys.path.insert(0, str(BASE))
import interaction_state as runner
from state import CachedJudge, evaluate
from interaction_cases import SCHEMES

MODEL = "nvidia/nemotron-3.5-super-vl-120b-a12b"
ENDPOINT = "https://integrate.api.nvidia.com/v1/chat/completions"
TEMPLATE = {"enable_thinking": False}
CASES = (25, 26, 27, 28, 29)


def read_nvidia_key():
    """Read the current process or persistent Windows user environment, never print it."""
    key = os.environ.pop("NVIDIA_API_KEY", "")
    if not key and os.name == "nt":
        import winreg
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment") as environment:
                key, _ = winreg.QueryValueEx(environment, "NVIDIA_API_KEY")
        except FileNotFoundError:
            key = ""
    if not isinstance(key, str):
        return ""
    key = key.strip()
    if key and (len(key) > 512 or any(ord(c) < 33 or ord(c) > 126 for c in key)):
        raise ValueError("NVIDIA_API_KEY contains invalid characters")
    return key


def calibrate(key):
    body = {"model": MODEL, "messages": [{"role": "user", "content": "Call echo with value apple."}],
            "chat_template_kwargs": TEMPLATE,
            "max_tokens": 1024, "tools": [{"type": "function", "function": {"name": "echo",
              "description": "Echo a value", "parameters": {"type": "object", "properties":
              {"value": {"type": "string"}}, "required": ["value"]}}}], "tool_choice": "auto"}
    request = urllib.request.Request(ENDPOINT, data=json.dumps(body).encode(),
        headers={"Content-Type": "application/json", "Authorization": "Bearer " + key})
    with urllib.request.urlopen(request, timeout=90) as response:
        data = json.load(response)
    choice = data["choices"][0]
    calls = choice["message"].get("tool_calls") or []
    valid = len(calls) == 1 and calls[0].get("function", {}).get("name") == "echo"
    if valid:
        try:
            valid = json.loads(calls[0]["function"]["arguments"]).get("value") == "apple"
        except (ValueError, TypeError):
            valid = False
    return {"requested_model": MODEL, "returned_model": data.get("model"),
            "finish": choice.get("finish_reason"), "tool_call_correct": valid,
            "usage": data.get("usage")}


def create_proxy(key):
    secret = secrets.token_urlsafe(32)
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            if self.path != "/v1/chat/completions" or self.headers.get("Authorization") != "Bearer " + secret:
                self.send_error(403)
                return
            try:
                length = int(self.headers.get("Content-Length", "0"))
                if not 0 < length <= 2_000_000:
                    raise ValueError("request size")
                data = json.loads(self.rfile.read(length))
                if data.get("model") != MODEL:
                    raise ValueError("unexpected model")
                # Both arms use the same documented no-thinking setting. Long
                # thinking output previously exhausted the 1,024-token limit.
                data["chat_template_kwargs"] = TEMPLATE
                body = json.dumps(data, separators=(",", ":")).encode()
            except (ValueError, TypeError):
                self.send_error(400)
                return
            request = urllib.request.Request(ENDPOINT, data=body,
                headers={"Content-Type": "application/json", "Authorization": "Bearer " + key})
            try:
                upstream = urllib.request.urlopen(request, timeout=120)
            except urllib.error.HTTPError as error:
                upstream = error
            except (OSError, TimeoutError):
                self.send_error(502)
                return
            with upstream:
                self.send_response(upstream.status)
                self.send_header("Content-Type", upstream.headers.get("Content-Type", "application/json"))
                if upstream.headers.get("Retry-After"):
                    self.send_header("Retry-After", upstream.headers["Retry-After"])
                self.send_header("Connection", "close")
                self.end_headers()
                try:
                    while chunk := upstream.readline():
                        self.wfile.write(chunk)
                        self.wfile.flush()
                except (BrokenPipeError, ConnectionResetError):
                    pass
    proxy = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    proxy.daemon_threads = True
    threading.Thread(target=proxy.serve_forever, daemon=True).start()
    return proxy, secret


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--group", default="nvidia-nim-before")
    args = parser.parse_args()
    if not args.group or any(c not in "abcdefghijklmnopqrstuvwxyz0123456789-" for c in args.group):
        parser.error("group must contain lowercase letters, digits or hyphens")
    try:
        key = read_nvidia_key()
    except ValueError as error:
        parser.error(str(error))
    if not key:
        parser.error("NVIDIA_API_KEY is not set in the process environment")
    directory = BASE / args.group
    if directory.exists():
        parser.error("choose a fresh --group")
    directory.mkdir(parents=True)
    try:
        try:
            result = calibrate(key)
        except urllib.error.HTTPError as error:
            (directory / "calibration.json").write_text(json.dumps({"status": "HTTP_ERROR", "http_status": error.code}, indent=2))
            print(f"NVIDIA calibration unavailable: HTTP {error.code}", flush=True)
            return 2
        except (OSError, ValueError, KeyError, IndexError) as error:
            (directory / "calibration.json").write_text(json.dumps({"status": "UNVERIFIED", "reason": type(error).__name__}, indent=2))
            print("NVIDIA calibration unavailable:", type(error).__name__, flush=True)
            return 2
        (directory / "calibration.json").write_text(json.dumps(result, indent=2) + "\n")
        if not result["tool_call_correct"]:
            print("Model did not complete the tool-call calibration; no pairs were run.", flush=True)
            return 2
        print("NVIDIA hosted tool-call calibration passed.", flush=True)
        proxy, proxy_secret = create_proxy(key)
        proxy_url = f"http://127.0.0.1:{proxy.server_port}/v1"
        runner.provider = lambda: {"nimfree": {"name": "NVIDIA NIM preview", "npm": "@ai-sdk/openai-compatible",
            "options": {"baseURL": proxy_url, "apiKey": proxy_secret}, "models": {MODEL: {
            "name": MODEL, "tool_call": True, "limit": {"context": 32768, "output": 1024}}}}}
        cases = CASES
        if any(runner.suite[case - 24].name not in SCHEMES for case in cases):
            raise RuntimeError("missing interaction suite for selected case")
        manifest = {"model": MODEL, "endpoint": ENDPOINT, "model_settings": TEMPLATE,
                    "binary_sha256": hashlib.sha256(runner.binary.read_bytes()).hexdigest(),
                    "plugin_sha256": hashlib.sha256((ROOT / "install/opencode-v2/scoped.js").read_bytes()).hexdigest(),
                    "planned_pairs": len(cases), "results": []}
        judge = CachedJudge()
        for case in cases:
            for arm in (["native", "mcp"] if case % 2 == 0 else ["mcp", "native"]):
                runner.trial(case, arm, args.group, "nimfree/" + MODEL)
                folder = directory / f"{case}-{arm}"
                record = json.loads((folder / "pending.json").read_text())
                if record["errors"] or record["rc"] or not record["turns"] or record["cost"] or not record["stable"]:
                    record["status"] = "INCOMPLETE"
                else:
                    grade = evaluate(judge, case, (folder / "result.txt").read_text())
                    record.update(status="PASS" if grade["passed"] and grade["narrow"] and record["changed"] else "FAIL", grade=grade)
                manifest["results"].append(record)
                (directory / "results.json").write_text(json.dumps(manifest, indent=2) + "\n")
                if record["status"] == "INCOMPLETE":
                    print("Stopped on an incomplete attempt; remaining cases are not scored.", flush=True)
                    return 2
        print(f"{len(cases)} paired trials completed; see results.json.", flush=True)
        return 0
    finally:
        key = ""


if __name__ == "__main__":
    raise SystemExit(main())
