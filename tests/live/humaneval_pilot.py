"""Timed paired editing experiment with original HumanEval tests in a fresh WASI instance."""

import argparse
import gzip
import hashlib
import json
import math
import os
import random
import secrets
import subprocess
import tempfile
import time
import urllib.request
from pathlib import Path

import bench
import wasmtime as wasm

CACHE = bench.ROOT / "target/he"
DATA = "https://raw.githubusercontent.com/openai/human-eval/b9453e8f1865df0a0057a1383767caa400acfbcf/data/HumanEval.jsonl.gz"
PY = "https://github.com/vmware-archive/webassembly-language-runtimes/releases/download/python/3.12.0%2B20231211-040d5a6/python-3.12.0.wasm"
MODEL = "opencode/iceman-free"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def asset(url, digest):
    CACHE.mkdir(parents=True, exist_ok=True)
    path = CACHE / url.split("/")[-1]
    if not path.exists():
        with urllib.request.urlopen(url, timeout=35) as response:
            data = response.read(30000000)
        if sha(data) != digest:
            raise ValueError("download digest mismatch")
        path.write_bytes(data)
    data = path.read_bytes()
    if sha(data) != digest:
        raise ValueError("invalid cached input")
    return data


def grader(*, prompt_helpers=False):
    cfg = wasm.Config()
    cfg.consume_fuel = True
    engine = wasm.Engine(cfg)
    module = wasm.Module(
        engine,
        asset(PY, "e5dc5a398b07b54ea8fdb503bf68fb583d533f10ec3f930963e02b9505f7a763"),
    )
    linker = wasm.Linker(engine)
    linker.define_wasi()

    def grade(row, code):
        if len(code) > 32000 or "\x00" in code:
            return False
        token = secrets.token_hex(20)
        # Separate namespaces keep ordinary globals in the solution from shadowing test helpers.
        # Some benchmark tests call helper functions defined by the public prompt.
        # Load trusted originals independently so candidate code cannot replace them.
        helpers = row["prompt"] if prompt_helpers else ""
        seed = "import random; random.seed(20261218)" if prompt_helpers else ""
        program = f"""ns={{'__name__':'solution'}}
exec({code!r},ns)
{helpers}
{row["test"]}
{seed}
check(ns[{row["entry_point"]!r}])
print({token!r})"""
        output = bytearray()

        def collect(chunk):
            output.extend(chunk[: max(0, 4096 - len(output))])
            return len(chunk)

        wasi = wasm.WasiConfig()
        wasi.argv = ["python", "-I", "-S", "-c", program]
        wasi.stdout_custom = collect
        # No preopened directories, inherited descriptors, environment or network.
        with wasm.Store(engine) as store:
            store.set_limits(memory_size=128 * 1024 * 1024)
            store.set_fuel(2000000000)
            store.set_wasi(wasi)
            try:
                proc = linker.instantiate(store, module)
                proc.exports(store)["_start"](store)
            except wasm.ExitTrap as exc:
                if exc.code != 0:
                    return False
            except wasm.Trap:
                return False
        return bytes(output).endswith((token + "\n").encode())

    return grade


LOCAL_URL = "http://127.0.0.1:8000/v1"
LOCAL_ID = "qwen4-35b-a3b"


def attempt(
    binary,
    task,
    arm,
    timeout,
    grade,
    local=False,
    archive=None,
    mcp_only=False,
    coordinated=False,
):
    with tempfile.TemporaryDirectory(prefix="sg-he-") as tmp:
        parent = Path(tmp)
        root = parent / "work"
        root.mkdir()
        file = root / "solution.py"
        file.write_bytes(task["prompt"].encode())
        env = {k: v for k, v in os.environ.items() if not k.startswith("SLOPGATE_")}
        config = {
            "permission": {
                "*": "deny",
                "read": "allow",
                "external_directory": "deny",
                "edit": {
                    "*": "deny",
                    "solution.py": "allow",
                    "*/solution.py": "allow",
                    "*\\solution.py": "allow",
                },
            },
            "share": "disabled",
            "autoupdate": False,
        }
        model = MODEL
        if local:
            model = "local/" + LOCAL_ID
            config.update(
                enabled_providers=["local"],
                model=model,
                small_model=model,
                provider={
                    "local": {
                        "npm": "@ai-sdk/openai-compatible",
                        "name": "Local Qwen",
                        "options": {"baseURL": LOCAL_URL, "apiKey": "local"},
                        "models": {LOCAL_ID: {"name": LOCAL_ID, "tool_call": True}},
                    }
                },
            )
        if arm == "mcp":
            if coordinated:
                counts = parent / "read-counts.jsonl"
                env["SG_READ_COUNTS"] = str(counts)
                config["plugin"] = [
                    Path(__file__).resolve().with_name("observe_reads.mjs").as_uri()
                ]
            if mcp_only:
                config["permission"].update(read="deny", edit="deny")
            subprocess.run(
                [binary, "--root", root, "init"],
                env=env,
                check=True,
                capture_output=True,
                timeout=10,
            )
            policy = json.loads((root / ".slopgate/policy.json").read_bytes())
            policy["allowed_commands"] = []
            guard = parent / "guard.json"
            guard.write_text(json.dumps(policy))
            env["SLOPGATE_POLICY"] = str(guard)
            config["mcp"] = {
                "sg": {
                    "type": "local",
                    "environment": {"SLOPGATE_POLICY": str(guard)},
                    "command": [str(binary), "--root", str(root), "serve"],
                }
            }
            tools = (
                ["inspect", "patch_exact"]
                if mcp_only
                else ["inspect", "begin_task", "patch_exact", "verify_slop"]
            )
            for name in tools:
                config["permission"]["sg_" + name] = "allow"
        home = parent / "config"
        env.update(
            XDG_CONFIG_HOME=str(home),
            OPENCODE_DISABLE_AUTOUPDATE="true",
            OPENCODE_CONFIG_CONTENT=json.dumps(config),
        )
        if local:
            env["OPENCODE_DISABLE_MODELS_FETCH"] = "true"
            env["NO_PROXY"] = "127.0.0.1,localhost"
        if arm == "mcp" and local:
            check = subprocess.run(
                [bench.opencode_exe(), "mcp", "list"],
                check=False,
                env=env,
                cwd=root,
                capture_output=True,
                timeout=30,
            )
            if (
                check.returncode
                or b"connected" not in check.stdout
                or b"slopgate" not in check.stdout
            ):
                raise RuntimeError("SlopGate connection check failed")
        if coordinated and arm == "mcp":
            counts.write_text("", encoding="ascii")
        prompt = "Complete the Python function in solution.py according to its docstring. Edit only solution.py. Use any available read and edit tools. Shell commands and running tests are disabled. An independent grader will run tests afterward. Stop after saving and respond briefly."
        row = bench.run_client(
            bench.opencode_exe(), root, env, model, prompt, timeout, home, arm
        )
        data = (
            file.read_bytes()
            if file.is_file() and not file.is_symlink() and file.stat().st_size <= 64000
            else b""
        )
        if archive is not None:
            name = task["task_id"].replace("/", "-") + "-" + arm
            (archive / (name + ".txt")).write_bytes(data)
            if row["problem"]:
                (archive / (name + ".log")).write_bytes(
                    (parent / "cli-errors.log").read_bytes()[-8000:]
                )
        if coordinated and arm == "mcp":
            row["read_transforms"] = [
                json.loads(line) for line in counts.read_text().splitlines()
            ]
        row["candidate_sha256"] = sha(data)
        row["used_mcp"] = any(
            t.startswith("sg_") and status == "completed" for t, status in row["tools"]
        )
        row["passed"] = not row["problem"] and grade(
            task, data.decode("utf8", errors="replace")
        )
        return row


def summary(report):
    by = {}
    for r in report["rows"]:
        pair = by.setdefault(r["task"], {})
        if (
            r["arm"] in pair
            or r["model"] != report["model"]
            or (r["problem"] and r["passed"])
        ):
            raise ValueError("inconsistent trial")
        if any(s["prompt_sha256"] != r["prompt_sha256"] for s in pair.values()):
            raise ValueError("different prompts")
        pair[r["arm"]] = r
    pairs = [
        p
        for p in by.values()
        if len(p) == 2 and not any(r["problem"] for r in p.values())
    ]
    wins = sum(p["mcp"]["passed"] and not p["plain"]["passed"] for p in pairs)
    losses = sum(p["plain"]["passed"] and not p["mcp"]["passed"] for p in pairs)
    n = wins + losses
    return {
        "attempted": len(report["rows"]),
        "failed_to_complete": sum(bool(r["problem"]) for r in report["rows"]),
        "seconds_all_attempts": round(sum(r["elapsed_s"] for r in report["rows"]), 2),
        "completed_pairs": len(pairs),
        "mcp_only": wins,
        "plain_only": losses,
        "paired_delta_pp": round(100 * (wins - losses) / len(pairs), 2)
        if pairs
        else None,
        "exact_two_sided_p": min(
            1, 2 * sum(math.comb(n, i) for i in range(min(wins, losses) + 1)) / 2**n
        )
        if pairs
        else None,
        "arms": {
            arm: dict(
                passed=sum(p[arm]["passed"] for p in pairs),
                seconds=round(sum(p[arm]["elapsed_s"] for p in pairs), 2),
                mcp_used=sum(p[arm]["used_mcp"] for p in pairs),
                steps=sum(p[arm]["model_steps"] for p in pairs),
                **{
                    key: sum(p[arm]["tokens"][key] for p in pairs)
                    if pairs and all(key in (p[arm]["tokens"] or {}) for p in pairs)
                    else None
                    for key in (
                        "input",
                        "output",
                        "cache_read",
                        "cache_write",
                        "reasoning",
                    )
                },
            )
            for arm in ("mcp", "plain")
        },
    }


def main():
    started = time.monotonic()
    parser = argparse.ArgumentParser()
    parser.add_argument("--live", action="store_true")
    parser.add_argument(
        "--local-qwen",
        action="store_true",
        help="Use qwen4-35b-a3b via local OpenCode provider",
    )
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument(
        "--mcp-only",
        action="store_true",
        help="Disable native read and edit tools in the local MCP arm and reverse paired order",
    )
    sample = parser.add_mutually_exclusive_group()
    sample.add_argument(
        "--fresh", action="store_true", help="Use ranks 25-36 in the fixed task order"
    )
    sample.add_argument(
        "--holdout", action="store_true", help="Use ranks 13-24 in the fixed task order"
    )
    parser.add_argument(
        "--coordinated",
        action="store_true",
        help="Measure optional OpenCode read coordination",
    )
    args = parser.parse_args()
    if args.coordinated and (
        not args.local_qwen or args.mcp_only or args.fresh or args.holdout
    ):
        parser.error("coordinated mode requires the original optional local comparison")
    if args.mcp_only and not args.local_qwen:
        parser.error("--mcp-only requires --local-qwen")
    if args.out.exists():
        parser.error("choose a new output")
    archive = None
    if args.live and args.local_qwen:
        with urllib.request.urlopen(LOCAL_URL + "/models", timeout=8) as response:
            if LOCAL_ID not in [x["id"] for x in json.load(response)["data"]]:
                raise RuntimeError("Local model unavailable")
        archive = args.out.with_suffix(".candidates")
        archive.mkdir()
    data = asset(
        DATA, "b796127e635a67f93fb35c04f4cb03cf06f38c8072ee7cee8833d7bee06979ef"
    )
    tasks = sorted(
        map(json.loads, gzip.decompress(data).splitlines()),
        key=lambda r: sha(("sg-v1:" + r["task_id"]).encode()),
    )
    start = 24 if args.fresh else 12 if args.holdout else 0
    tasks = tasks[start : start + 12]
    grade = grader(prompt_helpers=args.fresh)
    for row in tasks:
        if not grade(row, row["prompt"] + row["canonical_solution"]) or grade(
            row, row["prompt"]
        ):
            raise ValueError("invalid control " + row["task_id"])
    print("12 reference solutions passed, 12 incomplete functions rejected", flush=True)
    rng = random.Random(20261218)
    plan = []
    for task in tasks:
        arms = ["plain", "mcp"]
        rng.shuffle(arms)
        if args.mcp_only:
            arms.reverse()
        plan.extend((task["task_id"], arm) for arm in arms)
    binary = bench.BINARY.resolve()
    report = {
        "binary_sha256": sha(binary.read_bytes()),
        "model": ("local/" + LOCAL_ID) if args.local_qwen else MODEL,
        "endpoint": LOCAL_URL if args.local_qwen else None,
        "client": subprocess.check_output(
            [bench.opencode_exe(), "--version"], text=True
        ).strip()
        if args.live
        else None,
        "runner_sha256": sha(
            Path(__file__).read_bytes() + Path(bench.__file__).read_bytes()
        ),
        "live": args.live,
        "holdout": args.holdout,
        "fresh": args.fresh,
        "coordinated": args.coordinated,
        "plugin_sha256": sha((bench.ROOT / "install/slopgate.mjs").read_bytes())
        if args.coordinated
        else None,
        "mcp_only": args.mcp_only,
        "exposed": ["inspect", "patch_exact"]
        if args.mcp_only
        else ["inspect", "begin_task", "patch_exact", "verify_slop"],
        "plan": plan,
        "controls": 12,
        "rows": [],
        "stop": "offline" if not args.live else "in_progress",
    }

    def save():
        report["summary"] = summary(report)
        report["elapsed_s"] = round(time.monotonic() - started, 2)
        args.out.write_text(json.dumps(report, indent=2) + "\n")

    save()
    if not args.live:
        return
    for task_id, arm in plan:
        if time.monotonic() - started > 6300:
            report["stop"] = "budget"
            break
        if sha(binary.read_bytes()) != report["binary_sha256"]:
            raise RuntimeError("binary changed")
        row = attempt(
            binary,
            next(t for t in tasks if t["task_id"] == task_id),
            arm,
            120,
            grade,
            args.local_qwen,
            archive,
            args.mcp_only,
            args.coordinated,
        )
        row["task"] = task_id
        report["rows"].append(row)
        print(
            task_id,
            arm,
            row["problem"],
            row["passed"],
            row["used_mcp"],
            row["elapsed_s"],
            flush=True,
        )
        save()
        if row["problem"] in {
            "provider_free_limit",
            "provider_or_cli_error",
            "incomplete_cli_run",
        }:
            report["stop"] = row["problem"]
            break
    else:
        report["stop"] = "complete"
    save()
    print(report["summary"])


if __name__ == "__main__":
    main()
