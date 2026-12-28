"""NIM/OpenCode paired scoped-repair trial on the six coordinated fixtures.

The agent receives only file tools. All model-authored Python is executed in
the existing WASI guest through a fixed public-test bridge or final grader.
"""
import argparse
import ast
import hashlib
import json
import shutil
import subprocess
import tempfile
import time
import urllib.error
from pathlib import Path

from coordinated_cases import EXERCISES
from nvidia_trial import MODEL, TEMPLATE, read_nvidia_key, calibrate, create_proxy, runner
from state import CachedJudge

ROOT = Path(__file__).resolve().parents[3]
BASE = ROOT / "target/repair-20261223-2344"
BINARY = ROOT / "target/release/slopgate.exe"
PUBLIC_ARGV = ["python", "-m", "unittest", "check_interactions"]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def adapted(text, name):
    return text.replace("from " + name + " import ", "from limits import ")


def grade(judge, case, source):
    checks = []
    for text in (case.public, case.held):
        result = judge.test("limits", source, adapted(text, case.name).encode(), details=True)
        checks.append({"green": result["green"], "count": result["count"], "tail": result["tail"]})
    def shape(code):
        tree = ast.parse(code)
        for node in ast.walk(tree):
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                node.body = []
        return ast.dump(tree)
    try:
        narrow = shape(source) == shape(case.source)
    except SyntaxError:
        narrow = False
    return {"passed": all(c["green"] for c in checks), "narrow": narrow, "checks": checks}


def attempt(case, arm, directory, proxy_url, proxy_secret, judge):
    output = directory / (case.name + "-" + arm)
    output.mkdir()
    files = {"limits.py": case.source, "check_api.py": adapted(case.public, case.name),
             "API.md": case.spec + "\n"}
    prompt = ("Fix the implementation in limits.py to satisfy this contract and the tests in check_api.py. "
              + case.spec + " Use the available file tools to save the fix on disk. Change only faulty method "
              "or function bodies. Preserve the interface. Do not run commands. Summarize the change in one sentence.")
    (output / "input.json").write_text(json.dumps({"prompt": prompt, "files": files}, indent=2), encoding="utf-8")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        root = Path(temp) / "sample"
        root.mkdir()
        profile = Path(temp) / "profile"
        profile.mkdir()
        for name, text in files.items():
            (root / name).write_text(text, encoding="utf-8")
        # This host-side bridge never imports the model's source. It runs the
        # pinned public fixture inside WASI and maps its failures to unittest.
        bridge = ("import unittest,sys\n"
                  "sys.dont_write_bytecode=True\n"
                  f"sys.path.insert(0,{str(BASE)!r})\n"
                  "from pathlib import Path\n"
                  "from guest import CachedJudge\n"
                  "from public_bridge import public_suite\n"
                  "Public=public_suite(CachedJudge(),'limits',Path('limits.py').read_text(),"
                  "Path('check_api.py').read_text().split('class Contracts(',1)[0],host=__name__)\n")
        (root / "check_interactions.py").write_text(bridge, encoding="utf-8")
        policy = Path(temp) / "approved.json"
        policy_data = json.loads((BASE / "defaults/.slopgate/policy.json").read_bytes())
        policy_data["allowed_commands"] = [PUBLIC_ARGV]
        policy.write_text(json.dumps(policy_data), encoding="utf-8")
        env = runner.default_env.copy()
        env.update(OPENCODE_DISABLE_MODELS_FETCH="true", HOME=str(profile), USERPROFILE=str(profile),
                   PAIR_LOG=str(output / "tools.jsonl"),
                   **{"XDG_" + k + "_HOME": str(profile / k) for k in ("CACHE", "CONFIG", "DATA", "STATE")})
        model = "nimfree/" + MODEL
        provider = {"nimfree": {"name": "NVIDIA NIM preview", "npm": "@ai-sdk/openai-compatible",
                    "options": {"baseURL": proxy_url, "apiKey": proxy_secret},
                    "models": {MODEL: {"name": MODEL, "tool_call": True,
                                        "limit": {"context": 32768, "output": 1024}}}}}
        cfg = {"model": model, "small_model": model, "plugins": [], "compaction": {"auto": False},
               "provider": provider}
        if arm == "mcp":
            runner.oc.register(cfg, BINARY, root, "general", v2=True)
            cfg["mcp"]["servers"]["slopgate"]["environment"]["SLOPGATE_POLICY"] = str(policy)
            env["SLOPGATE_SCOPED_TASK"] = json.dumps({"target": "limits.py", "caller": "check_api.py",
                "contract": "API.md", "stage": True, "autoRepair": True, "nativeRead": True,
                "behaviorModule": "check_interactions", "publicArgv": PUBLIC_ARGV})
        cfg["plugins"].append((BASE / "stepguard").as_posix())
        env["OPENCODE_CONFIG_CONTENT"] = json.dumps(cfg)
        args = [str(runner.cli), "run", "--standalone", "--agent", "build", "--format", "json", "--archived",
                "--title", "Python repair", "--model", model, "--print-logs", prompt]
        started = time.monotonic()
        with (output / "events.jsonl").open("wb") as stdout, (output / "stderr.log").open("wb") as stderr:
            try:
                rc = subprocess.run(args, env=env, cwd=root, stdout=stdout, stderr=stderr, timeout=90).returncode
            except subprocess.TimeoutExpired:
                rc = 124
        seconds = round(time.monotonic() - started, 2)
        events = [json.loads(line) for line in (output / "events.jsonl").read_bytes().splitlines() if line.startswith(b"{")]
        calls = [e["part"]["tool"] for e in events if e.get("type") == "tool_use"]
        done = [e["part"] for e in events if e.get("type") == "step_finish"]
        errors = [e.get("error", {}).get("type", "error") for e in events if e.get("type") == "error"]
        source = (root / "limits.py").read_text(encoding="utf-8")
        (output / "result.txt").write_text(source, encoding="utf-8")
        stable = all((root / name).read_text(encoding="utf-8") == text for name, text in files.items() if name != "limits.py")
        logs = (output / "stderr.log").read_text(encoding="utf-8", errors="replace")
        connected = 'mcp connected" server=slopgate tools=' in logs
        result = {"name": case.name, "arm": arm, "seconds": seconds, "rc": rc, "calls": calls,
                  "changed": source != case.source, "stable": stable, "turns": len(done), "errors": errors,
                  "connected": connected, "output_tokens": sum(p["tokens"]["output"] for p in done),
                  "cost": sum(float(p.get("cost", 0)) for p in done)}
        if rc or errors or not done or result["cost"] or not stable or connected != (arm == "mcp"):
            result["status"] = "INCOMPLETE"
        else:
            result["grade"] = grade(judge, case, source)
            result["status"] = "PASS" if result["changed"] and result["grade"]["passed"] and result["grade"]["narrow"] else "FAIL"
        return result


def carry_forward(folder, output, report):
    """Keep completed pairs and resume after an interrupted OpenCode attempt."""
    raw = (folder / "results.json").read_bytes()
    prior = json.loads(raw)
    for field in ("model", "settings", "binary_sha256", "plugin_sha256", "planned_pairs"):
        if prior[field] != report[field]:
            raise ValueError(f"previous {field} mismatch")
    plan = [(case, arm) for index, case in enumerate(EXERCISES)
            for arm in (["native", "mcp"] if index % 2 == 0 else ["mcp", "native"])]
    if not prior["results"] or len(prior["results"]) > len(plan) or prior["complete"]:
        raise ValueError("expected an interrupted run")
    kept = {}
    interrupted = []
    for (case, arm), row in zip(plan, prior["results"]):
        if (row["name"], row["arm"]) != (case.name, arm):
            raise ValueError("unexpected attempt order")
        if row["cost"] or not row["stable"] or row["connected"] != (arm == "mcp"):
            raise ValueError("check cost, isolation and client connection before resuming")
        if row["status"] == "INCOMPLETE":
            interrupted.append(row)
            continue
        if row["status"] not in ("PASS", "FAIL"):
            raise ValueError("unknown outcome")
        name = case.name + "-" + arm
        inputs = json.loads((folder / name / "input.json").read_bytes())
        if inputs["files"] != {"limits.py": case.source, "check_api.py": adapted(case.public, case.name),
                               "API.md": case.spec + "\n"}:
            raise ValueError("previous fixture mismatch")
        (output / name).mkdir()
        for item in ("input.json", "events.jsonl", "result.txt", "tools.jsonl", "stderr.log"):
            if item == "tools.jsonl" and not (folder / name / item).exists():
                continue
            shutil.copyfile(folder / name / item, output / name / item)
        kept[(case.name, arm)] = row
    report["resume"] = {"prior_sha256": hashlib.sha256(raw).hexdigest(), "interrupted": interrupted}
    return kept


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--preflight", action="store_true")
    p.add_argument("--resume-from", type=Path, help="Keep scored attempts from an interrupted run.")
    args = p.parse_args()
    if args.out.exists():
        p.error("choose a fresh output directory")
    args.out.mkdir(parents=True)
    args.out = args.out.resolve()
    report = {"model": MODEL, "settings": TEMPLATE, "binary_sha256": digest(BINARY),
              "plugin_sha256": digest(ROOT / "install/opencode-v2/scoped.js"),
              "planned_pairs": len(EXERCISES), "preflight": [], "results": [], "complete": False}
    def save():
        (args.out / "results.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    judge = CachedJudge()
    for case in EXERCISES:
        bad, good = grade(judge, case, case.source), grade(judge, case, case.reference)
        same = all(a["count"] == b["count"] and b["count"] > 0 for a, b in zip(bad["checks"], good["checks"]))
        assertion = any("FAILED (failures=" in r["tail"] for r in bad["checks"])
        okay = not bad["passed"] and good["passed"] and good["narrow"] and same and assertion
        report["preflight"].append({"case": case.name, "pass": okay, "starter": bad, "reference": good})
        save()
        print("preflight", case.name, "PASS" if okay else "FAIL", flush=True)
        if not okay:
            return 2
    if args.preflight:
        return 0
    key = read_nvidia_key()
    if not key:
        print("NVIDIA credential unavailable", flush=True)
        return 2
    try:
        report["calibration"] = calibrate(key)
    except (urllib.error.HTTPError, OSError, ValueError, KeyError) as error:
        report["calibration"] = {"error": type(error).__name__, "http_status": getattr(error, "code", None)}
        save()
        return 2
    save()
    if not report["calibration"]["tool_call_correct"]:
        return 2
    kept = {}
    if args.resume_from:
        prior = json.loads((args.resume_from / "results.json").read_bytes())
        if prior["calibration"]["returned_model"] != report["calibration"]["returned_model"]:
            raise ValueError("provider model changed")
        kept = carry_forward(args.resume_from, args.out, report)
    proxy, secret = create_proxy(key)
    try:
        for index, case in enumerate(EXERCISES):
            for arm in (["native", "mcp"] if index % 2 == 0 else ["mcp", "native"]):
                row = kept.get((case.name, arm))
                if row is None:
                    row = attempt(case, arm, args.out, f"http://127.0.0.1:{proxy.server_port}/v1", secret, judge)
                report["results"].append(row)
                save()
                print(case.name, arm, row["status"], row["seconds"], flush=True)
                if row["status"] == "INCOMPLETE":
                    return 2
        report["complete"] = True
        save()
        return 0
    finally:
        proxy.shutdown()
        proxy.server_close()


if __name__ == "__main__":
    raise SystemExit(main())
