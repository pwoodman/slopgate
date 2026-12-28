"""Run or audit automatic workflow selection on the original HumanEval sample."""

import argparse
import gzip
import json
import os
import random
import subprocess
import tempfile
import time
from pathlib import Path

import bench
import humaneval_pilot as he
import route_trial as trial

PROMPT = "Complete the Python function in solution.py according to its docstring. Edit only solution.py. Use any available read and edit tools. Shell commands and running tests are disabled. An independent grader will run tests afterward. Stop after saving and respond briefly."


def attempt(task, arm, grade, exe):
    with tempfile.TemporaryDirectory(prefix="sg-auto-") as folder:
        parent = Path(folder)
        root = parent / "work"
        root.mkdir()
        file = root / "solution.py"
        file.write_bytes(task["prompt"].encode())
        env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("SLOPGATE_", "OPENCODE_"))
        }
        config = trial.study.config(
            root, trial.study.HARD["cache"], "plain", parent / "guard.json"
        )
        config["permission"] = {
            "*": "deny",
            "read": "allow",
            "external_directory": "deny",
            "edit": {
                "*": "deny",
                "solution.py": "allow",
                "*/solution.py": "allow",
                "*\\solution.py": "allow",
            },
        }
        start = time.monotonic()
        profile = "plain"
        if arm == "mcp":
            profile = trial.launcher.choose_profile(bench.BINARY, root, env)
            trial.launcher.register(config, bench.BINARY, root, profile)
        elapsed = round(time.monotonic() - start, 4)
        if "mcp" in config or "plugin" in config:
            raise ValueError("standalone project unexpectedly registered tools")
        home = parent / "config"
        env.update(
            XDG_CONFIG_HOME=str(home),
            OPENCODE_DISABLE_AUTOUPDATE="true",
            OPENCODE_DISABLE_MODELS_FETCH="true",
            NO_PROXY="127.0.0.1,localhost",
            OPENCODE_CONFIG_CONTENT=json.dumps(config),
        )
        row = bench.run_client(exe, root, env, config["model"], PROMPT, 120, home, arm)
        answer = (
            file.read_text(encoding="utf8")
            if file.is_file() and not file.is_symlink() and file.stat().st_size <= 64000
            else ""
        )
        prefix = 0
        for x, y in zip(task["prompt"], answer):
            if x != y:
                break
            prefix += 1
        passed = grade(task, answer)
        row.update(
            task=task["task_id"],
            profile=profile,
            selection_s=elapsed,
            used_mcp=any(t.startswith("slopgate_") for t, _ in row["tools"]),
            config_sha256=he.sha(json.dumps(config, sort_keys=True).encode()),
            candidate_sha256=he.sha(answer.encode()),
            saved_edit={"prefix_chars": prefix, "suffix": answer[prefix:]},
            saved_code_passed=passed,
            passed=not row["problem"] and passed,
        )
        return row


def main():
    p = argparse.ArgumentParser(description=__doc__)
    mode = p.add_mutually_exclusive_group(required=True)
    mode.add_argument("--live", action="store_true")
    mode.add_argument("--audit", action="store_true")
    p.add_argument("--report", type=Path, required=True)
    p.add_argument("--binary", type=Path, default=bench.BINARY)
    args = p.parse_args()
    bench.BINARY = args.binary.resolve(strict=True)
    if args.live and args.report.exists():
        p.error("choose a new path")
    raw = he.asset(
        he.DATA, "b796127e635a67f93fb35c04f4cb03cf06f38c8072ee7cee8833d7bee06979ef"
    )
    tasks = {
        r["task_id"]: r for r in map(json.loads, gzip.decompress(raw).splitlines())
    }
    rng = random.Random(20261218)
    plan = []
    grade = he.grader()
    for name in sorted(tasks, key=lambda t: he.sha(("sg-v1:" + t).encode()))[:12]:
        c = tasks[name]
        if not grade(c, c["prompt"] + c["canonical_solution"]) or grade(c, c["prompt"]):
            raise ValueError("calibration")
        arms = ["plain", "mcp"]
        rng.shuffle(arms)
        plan.extend([name, a] for a in arms)
    binary = he.sha(bench.BINARY.read_bytes())
    # Standalone sessions load no MCP plugin. Only bind code used for this route.
    inputs = {k: v for k, v in trial.inputs().items() if not k.endswith(".mjs")}
    for f in [Path(__file__).resolve(), Path(he.__file__)]:
        inputs[f.name] = he.sha(f.read_bytes())
    if args.live:
        exe = bench.opencode_exe()
        d = {
            "binary_sha256": binary,
            "model": "local/" + he.LOCAL_ID,
            "inputs": inputs,
            "rows": [],
            "plan": plan,
            "client": subprocess.check_output([exe, "--version"], text=True).strip(),
            "stop": "in_progress",
        }
        for task, arm in plan:
            if he.sha(bench.BINARY.read_bytes()) != binary:
                raise ValueError("binary drift")
            r = attempt(tasks[task], arm, grade, exe)
            d["rows"].append(r)
            args.report.write_text(json.dumps(d, indent=2) + "\n", encoding="utf8")
            d["summary"] = he.summary(d)
            print(task, arm, r["profile"], r["passed"], r["problem"], flush=True)
            args.report.write_text(json.dumps(d, indent=2) + "\n", encoding="utf8")
            if r["problem"] not in (None, "timeout"):
                raise ValueError("client error")
        d["stop"] = "complete"
        args.report.write_text(json.dumps(d, indent=2) + "\n", encoding="utf8")
    else:
        d = json.loads(args.report.read_bytes())
        if (
            d["stop"] != "complete"
            or d["plan"] != plan
            or plan != [[r["task"], r["arm"]] for r in d["rows"]]
            or d["summary"] != he.summary(d)
            or d["inputs"] != inputs
            or d["binary_sha256"] != binary
        ):
            raise ValueError("trial drift")
        if len({r["config_sha256"] for r in d["rows"]}) != 1:
            raise ValueError("unequal client settings")
        for r in d["rows"]:
            t = tasks[r["task"]]
            edit = r["saved_edit"]
            answer = t["prompt"][: edit["prefix_chars"]] + edit["suffix"]
            if (
                r["model"] != "local/" + he.LOCAL_ID
                or r["prompt_sha256"] != he.sha(PROMPT.encode())
                or r["profile"] != ("native" if r["arm"] == "mcp" else "plain")
                or r["used_mcp"]
                or any(k.startswith("slopgate_") for k, _ in r["tools"])
            ):
                raise ValueError("wrong configuration")
            passed = grade(t, answer)
            if (
                he.sha(answer.encode()) != r["candidate_sha256"]
                or passed != r["saved_code_passed"]
                or (passed and not r["problem"]) != r["passed"]
            ):
                raise ValueError("grade drift")
        print(d["summary"])


if __name__ == "__main__":
    main()
