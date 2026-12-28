"""Black-box checks against a real MCP server, no model or network."""

import argparse
import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path


def check(condition, detail):
    if not condition:
        raise AssertionError(detail)


def evaluate(root, binary):
    calls = []

    def write(path, source):
        p = root / path
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(source, encoding="utf8")

    def call(name, **args):
        calls.append(
            {
                "jsonrpc": "2.0",
                "id": len(calls),
                "method": "tools/call",
                "params": {
                    "name": name,
                    "arguments": args,
                    "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"},
                },
            }
        )
        return len(calls) - 1

    def probe(kind, target):
        return call("probe", kind=kind, target=target)

    review = {
        "invoices.ts": (
            "const tenant = req.headers['x-tenant-id'];\ncache.get(id);\nqueue.add(job);\nInvoice.update(req.body);\nInvoice.findById(id);",
            {"tenant_input", "tenant_cache", "tenant_job", "api_payload", "api_object"},
        ),
        "service.py": ("requests.get(url, verify=False)", {"tls"}),
        "client.ts": ("async function load(){ return fetch(url); }", {"api_response"}),
        "Camera.cs": (
            'using UnityEngine;\nclass Camera : MonoBehaviour { void Update(){ GameObject.Find("Player"); } void OnEnable(){ bus.Click += Click; } }',
            {"unity_lookup", "unity_event"},
        ),
        "Player.gd": (
            "extends CharacterBody2D\nfunc _process(delta):\n    move_and_slide()\n    add_child(scene.instantiate())",
            {"godot_physics", "godot_node"},
        ),
        "scene.js": (
            "import * as THREE from 'three';\nconst mesh = new THREE.BoxGeometry();\nrequestAnimationFrame(draw);",
            {"three_resource", "three_loop"},
        ),
        "safe.js": ("// Invoice.update(req.body)\nrequestAnimationFrame(draw);", set()),
        "physics.gd": (
            "extends CharacterBody2D\nfunc _physics_process(delta):\n    move_and_slide()",
            set(),
        ),
    }
    reviews = {}
    for file, (source, expected) in review.items():
        write(file, source)
        reviews[file] = (probe("review", file), call("inspect", path=file), expected)
    unused = {
        "s.py": (
            "def _helper(): return 1\ndef public():\n    ignored = 7 # ignored\n    keep = 42\n    return keep, 'ignored'\n",
            {"_helper", "ignored"},
        ),
        "ui.ts": (
            "export const api=1; export function load(){const lost=1; return api;} function stale(){}",
            {"lost", "stale"},
        ),
        "main.rs": (
            "fn main(){let lost=2;} pub fn api(){} fn old(){} #[test] fn tested(){}",
            {"lost", "old"},
        ),
        "Hook.cs": ("class Hook { void Update(){ int lost=2; } }", {"lost"}),
        "node.gd": (
            "extends Node\nfunc _ready():\n    var lost = 42\n    var kept = 1\n    print(kept)\n",
            {"lost"},
        ),
        "keep.js": ("function callback(){}; on('change', callback);", set()),
    }
    combined = probe("review", "ui.ts")
    candidates = []
    for file, (source, expected) in unused.items():
        write(file, source)
        candidates.append((file, probe("unused", file), expected))
    write("broken.py", "def broken(:\n")
    errors = [
        call("probe", kind="dependencies"),
        probe("unused", "broken.py"),
        probe("unused", "../no.py"),
        probe("review", ".slopgate/task.json"),
        probe("dependencies", "safe.js"),
    ]
    write("package.json", '{"dependencies":{"three":"1.2.3","missing":"latest"}}')
    write(
        "package-lock.json",
        '{"lockfileVersion":3,"packages":{"":{"dependencies":{"three":"1.2.3"}},"node_modules/three":{"version":"1.2.4"}}}',
    )
    write("Packages/manifest.json", '{"dependencies":{"com.company.core":"1.2.3"}}')
    write(
        "Packages/packages-lock.json",
        '{"dependencies":{"com.company.core":{"version":"1.2.3"}}}',
    )
    write("Cargo.toml", '[dependencies]\nalias={package="real",version="=1.0.0"}\n')
    write("Cargo.lock", '[[package]]\nname="real"\nversion="1.0.1"\n')
    write("requirements.txt", "requests==2.30.0\npytest>=7\n")
    deps = [
        (probe("dependencies", file), count)
        for file, count in [
            ("package.json", 3),
            ("Packages/manifest.json", 0),
            ("Cargo.toml", 1),
            ("requirements.txt", 1),
        ]
    ]
    write(
        "npm-audit.json",
        json.dumps(
            {
                "auditReportVersion": 2,
                "vulnerabilities": {
                    "a": {"severity": "low", "fixAvailable": False},
                    "z": {"severity": "critical", "fixAvailable": {"name": "z"}},
                },
                "metadata": {"vulnerabilities": {"total": 2}},
            }
        ),
    )
    audit = probe("dependencies", "npm-audit.json")
    manifest = call("inspect", path="package.json")
    write(
        "issues/43.md", "Unrelated\n" + "\u754c" * 100 + " HTTP 429 retry token=hide_me"
    )
    for i in range(6):
        write(f"docs/api{i}.md", "HTTP after retry 429 " + "x" * 500)
    research = probe("research", "HTTP 429 retry")
    a, b = [call("inspect", path=x) for x in ("safe.js", "physics.gd")]
    for _ in range(2):
        repeat = call("inspect", path="safe.js")
        call("inspect", path="physics.gd")
    edit = call(
        "patch_exact",
        path="safe.js",
        expected_hash=hashlib.sha256((root / "safe.js").read_bytes()).hexdigest(),
        search="draw",
        replace="redraw",
    )
    reset = call("inspect", path="physics.gd")
    changed = call("inspect", path="safe.js")
    # The read history and edit reset depend on the previous request finishing.
    # A pipelined stream can execute later reads before the preceding edit.
    import threading
    rows = []
    with subprocess.Popen([binary, "--root", root, "serve"],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as server:
        timer = threading.Timer(40, server.kill)
        timer.start()
        try:
            for request in calls:
                server.stdin.write((json.dumps(request) + "\n").encode())
                server.stdin.flush()
                rows.append(json.loads(server.stdout.readline()))
            server.stdin.close()
            check(server.wait(timeout=10) == 0, "server exit")
        finally:
            timer.cancel()
            timer.join()
    check([r["id"] for r in rows] == list(range(len(calls))), "missing replies")

    def body(i):
        r = rows[i]["result"]
        check(r["isError"] is False, (calls[i], r))
        return r["structuredContent"]

    for file, (i, j, expected) in reviews.items():
        got = {x["check"] for x in body(i)["items"]}
        check(got == expected, (file, got, expected))
        if expected:
            check(body(i)["items"][0]["review"] in body(j).get("review", ""), file)
    check(
        {x["name"] for x in body(combined)["unused_candidates"]["items"]}
        == {"lost", "stale"},
        body(combined),
    )
    for file, i, expected in candidates:
        check({x["name"] for x in body(i)["items"]} == expected, (file, body(i)))
    for i in errors:
        check(rows[i]["result"]["isError"], calls[i])
    for i, total in deps:
        check(body(i)["total"] == total, body(i))
    check(
        body(audit)["items"][0]
        == {"dependency": "z", "severity": "critical", "fix_reported": True},
        body(audit),
    )
    check("dependencies" in body(manifest)["review"], body(manifest))
    doc = body(research)
    hits = doc["result"]["hits"]
    check(
        0 < len(hits) <= 3
        and hits[0]["section"] == "issues/43.md:2"
        and doc["truncated"],
        doc,
    )
    check("hide_me" not in str(doc) and "HTTP 429 retry" in hits[0]["excerpt"], doc)
    size = len(json.dumps(doc, ensure_ascii=False, separators=(",", ":")).encode())
    check(size <= 2000, size)
    check(
        "retry_hint" not in body(a)
        and "retry_hint" not in body(b)
        and "retry_hint" in body(repeat),
        body(repeat),
    )
    body(edit)
    check(
        "retry_hint" not in body(reset)
        and "redraw" in body(changed)["text"]
        and "retry_hint" not in body(changed),
        body(reset),
    )
    with tempfile.TemporaryDirectory() as single:
        single_root = Path(single)
        (single_root / "package.json").write_bytes((root / "package.json").read_bytes())
        (single_root / "package-lock.json").write_bytes(
            (root / "package-lock.json").read_bytes()
        )
        req = {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "probe",
                "arguments": {"kind": "dependencies"},
                "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"},
            },
        }
        raw = subprocess.run(
            [binary, "--root", single_root, "serve"],
            input=(json.dumps(req) + "\n").encode(),
            capture_output=True,
            check=True,
            timeout=20,
        )
        inferred = json.loads(raw.stdout)["result"]["structuredContent"]
        check(
            inferred.pop("manifest") == "package.json" and inferred == body(deps[0][0]),
            inferred,
        )
    return {
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "calls": len(calls) + 1,
        "root_manifest_inferred": True,
        "review_files": len(reviews),
        "unused_files": len(candidates),
        "manifests": len(deps),
        "expected_errors": len(errors),
        "research_bytes": size,
        "alternating_reads_and_edit_reset": True,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--binary",
        type=Path,
        default=Path("target/release/slopgate" + (".exe" if os.name == "nt" else "")),
    )
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        report = evaluate(Path(tmp), args.binary.resolve())
    print(json.dumps(report))
    if args.out:
        args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
