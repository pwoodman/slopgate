"""Opt-in loopback model smoke test using a single read-only MCP tool."""

import argparse
import hashlib
import json
import os
import subprocess
import tempfile
import urllib.request
from pathlib import Path


def run(binary, model, case):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        (root / "issues").mkdir()
        (root / "issues/218.md").write_text(
            "Invoice retry duplicates after a timeout were fixed by keeping the same idempotency key across retries. Tracked in PAY-7426.",
            encoding="utf8",
        )
        (root / "issues/39.md").write_text(
            "Invoice PDF rendering timeout. Tracked in PAY-2841.", encoding="utf8"
        )
        (root / "billing.ts").write_text(
            "const tenant = req.headers['x-tenant-id'];\ncache.get(invoiceId);\nqueue.add(job);",
            encoding="utf8",
        )

        def rpc(method, **params):
            params["_meta"] = {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}
            line = json.dumps(
                {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
            )
            r = subprocess.run(
                [binary, "--root", root, "serve"],
                input=(line + "\n").encode(),
                capture_output=True,
                timeout=20,
                check=True,
            )
            return json.loads(r.stdout)["result"]

        tool = next(t for t in rpc("tools/list")["tools"] if t["name"] == "probe")
        spec = {
            "type": "function",
            "function": {
                "name": "probe",
                "description": tool["description"],
                "parameters": tool["inputSchema"],
            },
        }
        prompt = "Use the provided MCP tool to review billing.ts for multi-tenant risks and find the local issue about invoice retry duplicates. Give the ticket ID and file citation, the earlier fix, and one concrete isolation test. Under 100 words."
        if case == "graphics":
            (root / "scene.ts").write_text(
                "import * as THREE from 'three';\nexport function mount(){\n const material = new THREE.MeshStandardMaterial();\n const obsolete = 1;\n renderer.setAnimationLoop(draw);\n return material;\n}",
                encoding="utf8",
            )
            prompt = "Use the provided tool to review scene.ts for lifecycle risks and identify unused bindings. Cite specific line numbers and a concrete test for repeat mounts. Under 100 words."
        if case == "dependencies":
            (root / "package.json").write_text(
                '{"dependencies":{"three":"0.175.0","zod":"3.24.1"}}', encoding="utf8"
            )
            (root / "package-lock.json").write_text(
                '{"lockfileVersion":3,"packages":{"":{"dependencies":{"three":"0.175.0","zod":"3.24.1"}},"node_modules/three":{"version":"0.174.0"},"node_modules/zod":{"version":"3.24.1"}}}',
                encoding="utf8",
            )
            prompt = "Check the npm project's direct dependencies with the provided tool. Identify any affected package and explain the specific issue and what the check cannot establish. Under 75 words."
        messages = [{"role": "user", "content": prompt}]
        history = []
        usage = []
        for _ in range(4):
            payload = {
                "model": model,
                "case": case,
                "messages": messages,
                "tools": [spec],
                "temperature": 0,
                "max_tokens": 1400,
                "chat_template_kwargs": {"enable_thinking": False},
            }
            req = urllib.request.Request(
                "http://127.0.0.1:8000/v1/chat/completions",
                data=json.dumps(payload).encode(),
                headers={"Content-Type": "application/json"},
            )
            with urllib.request.urlopen(req, timeout=120) as res:
                data = json.load(res)
            msg = data["choices"][0]["message"]
            usage.append(
                {
                    k: data.get("usage", {}).get(k)
                    for k in ["prompt_tokens", "completion_tokens"]
                }
            )
            calls = msg.get("tool_calls") or []
            if not calls:
                answer = msg.get("content") or ""
                break
            messages.append(
                {
                    "role": "assistant",
                    "content": msg.get("content") or "",
                    "tool_calls": calls,
                }
            )
            for c in calls:
                f = c["function"]
                a = json.loads(f["arguments"])
                if (
                    f["name"] != "probe"
                    or a.get("kind")
                    not in {"review", "research", "unused", "dependencies"}
                    or len(history) >= 5
                ):
                    raise RuntimeError(f)
                r = rpc("tools/call", name="probe", arguments=a)
                text = r["content"][0]["text"]
                history.append(
                    {
                        "args": a,
                        "bytes": len(text.encode()),
                        "error": r["isError"],
                        "evidence": text,
                    }
                )
                messages.append(
                    {"role": "tool", "tool_call_id": c["id"], "content": text}
                )
        else:
            raise RuntimeError("No final reply within four turns")
        return {
            "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
            "model": model,
            "case": case,
            "prompt": prompt,
            "provided_tools": ["probe"],
            "calls": history,
            "usage": usage,
            "answer": answer,
        }


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--model", default="qwen4-35b-a3b")
    parser.add_argument(
        "--case", choices=["tenant", "graphics", "dependencies"], default="tenant"
    )
    args = parser.parse_args()
    binary = Path("target/release/slopgate" + (".exe" if os.name == "nt" else ""))
    report = run(binary.resolve(), args.model, args.case)
    args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
    print(report["calls"], report["answer"])
