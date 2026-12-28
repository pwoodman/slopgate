"""Paired, local OpenCode repair study. Explicit --live is required for model calls."""

import argparse
import hashlib
import json
import math
import os
import random
import statistics
import subprocess
import tempfile
import time
import urllib.request
from collections import Counter
from pathlib import Path

import bench
from hard_cases import HARD

URL = "http://127.0.0.1:8000/v1"
MODEL = "qwen4-35b-a3b"
SEED = 20261219
LIMIT = 150
HERE = Path(__file__).resolve().parent
PLUGIN = bench.ROOT / "install/slopgate.mjs"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def prompt(case):
    return (
        case.ticket
        + f" Modify only {case.module}.py and tests/test_regression.py. Both already exist. "
        "Write meaningful unittest regressions. Run them against the original before fixing, "
        "then run the full suite. The only test command is python -m unittest discover -s tests. "
        "Use the available tools, combining edits with tests when supported. "
        "Preserve existing changes. Stop after verification and report briefly."
    )


def plan():
    rng = random.Random(SEED)
    names = sorted(HARD)
    rng.shuffle(names)
    return [
        [name, arm]
        for i, name in enumerate(names)
        for arm in (("plain", "mcp") if i % 2 else ("mcp", "plain"))
    ]


def calibrate():
    results = {}
    for name, c in HARD.items():
        fixed = c.source.replace(c.bug, c.fix)
        test = bench.suite(c.regression)
        result = bench.grade(c, fixed, test)
        if not (
            result["quality_pass"]
            and c.source.count(c.bug) == 1
            and bench.check(c, c.source, bench.suite(c.public)) == "PASS"
            and bench.check(c, c.source, bench.suite(c.hidden)) == "FAIL"
            and all(
                bench.check(c, c.source.replace(c.bug, m), bench.suite(c.hidden))
                == "FAIL"
                for m in c.mutants
            )
        ):
            raise ValueError((name, result))
        if bench.grade(c, fixed, bench.suite("self.assertTrue(True)"))["quality_pass"]:
            raise ValueError("tautological test accepted")
        results[name] = result
    return results


def config(root, case, arm, guard):
    perms = {"*": "deny", "external_directory": "deny"}
    conf = {
        "permission": perms,
        "share": "disabled",
        "autoupdate": False,
        "enabled_providers": ["local"],
        "model": "local/" + MODEL,
        "small_model": "local/" + MODEL,
        "provider": {
            "local": {
                "npm": "@ai-sdk/openai-compatible",
                "name": "Local Qwen",
                "options": {"baseURL": URL, "apiKey": "local"},
                "models": {MODEL: {"name": MODEL, "tool_call": True}},
            }
        },
    }
    if arm == "plain":
        allowed = {"*": "deny"}
        for f in (case.module + ".py", bench.TEST):
            for key in (f, "*/" + f, "*\\" + f.replace("/", "\\")):
                allowed[key] = "allow"
        perms.update(
            read="allow", edit=allowed, bash={"*": "deny", bench.COMMAND: "allow"}
        )
    else:
        for name in (
            "begin_task",
            "patch_exact",
            "inspect",
            "read_log",
            "run_smart",
            "finish_task",
        ):
            perms["sg_" + name] = "allow"
        conf["plugin"] = [PLUGIN.as_uri()]
        conf["mcp"] = {
            "sg": {
                "type": "local",
                "command": [str(bench.BINARY), "--root", str(root), "serve"],
                "environment": {
                    "SLOPGATE_POLICY": str(guard),
                    "SLOPGATE_PROFILE": "repair",
                },
            }
        }
    return conf


def score(case, code, tests, changed):
    expected = sorted([case.module + ".py", bench.TEST])
    grade = bench.grade(case, code, tests)
    grade["scope_pass"] = changed == expected
    grade["functional"] = grade["scope_pass"] and all(
        grade["checks"][k] == "PASS" for k in ("public", "hidden")
    )
    grade["strict"] = grade["scope_pass"] and grade["quality_pass"]
    return grade


def once(name, arm, exe):
    case = HARD[name]
    started = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="sg-repair-") as tmp:
        parent = Path(tmp)
        root = parent / "work"
        root.mkdir()
        bench.prepare(root, case)
        before = bench.fingerprint(root)
        env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("SLOPGATE_", "OPENCODE_"))
        }
        guard = parent / "guard.json"
        if arm == "mcp":
            subprocess.run(
                [bench.BINARY, "--root", root, "init"],
                check=True,
                capture_output=True,
                env=env,
                timeout=12,
            )
            policy = json.loads((root / ".slopgate/policy.json").read_bytes())
            policy["allowed_commands"] = [bench.COMMAND.split()]
            guard.write_text(json.dumps(policy), encoding="utf8")
        home = parent / "config"
        env.update(
            XDG_CONFIG_HOME=str(home),
            OPENCODE_DISABLE_AUTOUPDATE="true",
            OPENCODE_DISABLE_MODELS_FETCH="true",
            NO_PROXY="127.0.0.1,localhost",
            OPENCODE_CONFIG_CONTENT=json.dumps(config(root, case, arm, guard)),
        )
        setup = round(time.monotonic() - started, 3)
        row = bench.run_client(
            exe, root, env, "local/" + MODEL, prompt(case), LIMIT, home, arm
        )
        post = time.monotonic()
        after = bench.fingerprint(root)
        changed = sorted(
            k for k in set(before) | set(after) if before.get(k) != after.get(k)
        )

        def saved(path):
            f = root / path
            if f.is_file() and not f.is_symlink() and f.stat().st_size <= 64000:
                return f.read_text(encoding="utf8")
            return ""

        code = saved(case.module + ".py")
        tests = saved(bench.TEST)
        receipt = root / ".slopgate/acceptance.json"
        row.update(
            ticket=name,
            setup_s=setup,
            changed=changed,
            accepted=arm == "mcp"
            and receipt.is_file()
            and json.loads(receipt.read_bytes()).get("status") == "PASS",
            saved={"code": code, "tests": tests},
            grade=score(case, code, tests, changed),
        )
        row["grading_s"] = round(time.monotonic() - post, 3)
    row["wall_s"] = round(time.monotonic() - started, 3)
    return row


def passed(r, metric):
    return r["problem"] is None and r["exit"] == 0 and r["grade"][metric]


def summarize(rows):
    stats = {}
    for arm in ("plain", "mcp"):
        subset = [r for r in rows if r["arm"] == arm]
        if not subset:
            continue
        times = sorted(r["wall_s"] for r in subset)
        tokens = {
            k: sum(r["tokens"][k] for r in subset)
            if all(k in (r["tokens"] or {}) for r in subset)
            else None
            for k in ("input", "output", "cache_read", "cache_write", "reasoning")
        }
        successes = sum(passed(r, "strict") for r in subset)
        stats[arm] = {
            "attempts": len(subset),
            "functional": sum(passed(r, "functional") for r in subset),
            "strict": successes,
            "accepted": sum(r["accepted"] for r in subset),
            "killed": sum(r["grade"]["killed"] for r in subset),
            "mutants": sum(r["grade"]["total"] for r in subset),
            "original_red": sum(
                r["grade"]["checks"]["original"] == "FAIL" for r in subset
            ),
            "timeouts": sum(r["problem"] == "timeout" for r in subset),
            "steps": sum(r["model_steps"] for r in subset),
            "calls": sum(len(r["tools"]) for r in subset),
            "errors": sum(s == "error" for r in subset for _, s in r["tools"]),
            "tool_bytes": sum(
                r["tool_output_bytes"]
                + sum(x["error_bytes"] for x in r["measurements"])
                for r in subset
            ),
            "client_s": round(sum(r["elapsed_s"] for r in subset), 2),
            "setup_s": round(sum(r["setup_s"] for r in subset), 2),
            "grade_s": round(sum(r["grading_s"] for r in subset), 2),
            "wall_s": round(sum(times), 2),
            "median_s": round(statistics.median(times), 2),
            "p95_s": times[math.ceil(len(times) * 0.95) - 1],
            "tokens": tokens,
            "uncached_io_per_strict": round(
                (tokens["input"] + tokens["output"]) / successes, 1
            )
            if successes and None not in [tokens["input"], tokens["output"]]
            else None,
        }
    if len(rows) == len(plan()):
        pairs = {(r["ticket"], r["arm"]): r for r in rows}
        for metric in ["strict", "functional"]:
            wins = Counter()
            for name in HARD:
                a, b = (passed(pairs[name, k], metric) for k in ("plain", "mcp"))
                wins["tie" if a == b else "plain" if a else "mcp"] += 1
            n = wins["mcp"] + wins["plain"]
            stats[metric] = {
                "plain_only": wins["plain"],
                "mcp_only": wins["mcp"],
                "ties": wins["tie"],
                "sign_p": min(
                    1,
                    2
                    * sum(
                        math.comb(n, k)
                        for k in range(min(wins["mcp"], wins["plain"]) + 1)
                    )
                    / 2**n,
                ),
            }
    return stats


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--live", action="store_true")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.out.exists():
        parser.error("Use a new output name")
    start = time.monotonic()
    binary = sha(bench.BINARY.read_bytes())
    report = {
        "binary_sha256": binary,
        "runner_sha256": sha(Path(__file__).read_bytes()),
        "inputs": {
            f.name: sha(f.read_bytes())
            for f in [
                PLUGIN,
                HERE / "bench.py",
                HERE / "cases.py",
                HERE / "fresh.py",
                HERE / "hard_cases.py",
            ]
        },
        "plan": plan(),
        "controls": calibrate(),
        "model": "local/" + MODEL,
        "seed": SEED,
        "timeout": LIMIT,
        "rows": [],
        "stop": "controls",
    }
    print("Calibration passed", len(report["controls"]), flush=True)

    def save():
        report["total_s"] = round(time.monotonic() - start, 2)
        report["summary"] = summarize(report["rows"])
        args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")

    save()
    if not args.live:
        return
    with urllib.request.urlopen(URL + "/models", timeout=8) as response:
        if MODEL not in [r["id"] for r in json.load(response)["data"]]:
            raise ValueError("missing model")
    exe = bench.opencode_exe()
    report["client"] = subprocess.check_output([exe, "--version"], text=True).strip()
    report["stop"] = "in_progress"
    for name, arm in report["plan"]:
        if sha(bench.BINARY.read_bytes()) != binary:
            raise ValueError("binary changed")
        row = once(name, arm, exe)
        report["rows"].append(row)
        save()
        print(
            name,
            arm,
            row["problem"],
            row["grade"]["checks"],
            row["grade"]["killed"],
            row["elapsed_s"],
            flush=True,
        )
        if row["problem"] not in (None, "timeout"):
            report["stop"] = row["problem"]
            break
    else:
        report["stop"] = "complete"
    save()


if __name__ == "__main__":
    main()
