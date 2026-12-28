"""Paired trial of launcher defaults. Local model calls require --live."""

import argparse
import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

import bench
import repair_benchmark as study

sys.path.insert(0, str(bench.ROOT / "install"))
import opencode as launcher


def inputs():
    return {
        str(p.relative_to(bench.ROOT).as_posix()): study.sha(p.read_bytes())
        for p in [
            Path(__file__).resolve(),
            Path(study.__file__),
            Path(bench.__file__),
            Path(launcher.__file__),
            study.PLUGIN,
            study.PLUGIN.with_name("repair.mjs"),
            *[study.HERE / name for name in ("cases.py", "fresh.py", "hard_cases.py")],
        ]
    }


def once(name, arm, exe):
    c = study.HARD[name]
    started = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="sg-route-") as tmp:
        parent = Path(tmp)
        root = parent / "work"
        root.mkdir()
        bench.prepare(root, c)
        before = bench.fingerprint(root)
        env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("SLOPGATE_", "OPENCODE_"))
        }
        home = parent / "config"
        guard = parent / "guard.json"
        config = study.config(root, c, "plain", guard)
        profile = "plain"
        if arm == "mcp":
            subprocess.run(
                [bench.BINARY, "--root", root, "init"],
                check=True,
                env=env,
                capture_output=True,
                timeout=12,
            )
            policy = json.loads((root / ".slopgate/policy.json").read_bytes())
            policy["allowed_commands"] = [bench.COMMAND.split()]
            guard.write_text(json.dumps(policy))
            env["SLOPGATE_POLICY"] = str(guard)
            profile = launcher.choose_profile(bench.BINARY, root, env)
            launcher.register(config, bench.BINARY, root, profile)
            for tool in (
                "begin_task",
                "patch_exact",
                "inspect",
                "read_log",
                "run_smart",
                "finish_task",
            ):
                config["permission"]["slopgate_" + tool] = "allow"
        env.update(
            XDG_CONFIG_HOME=str(home),
            OPENCODE_DISABLE_AUTOUPDATE="true",
            OPENCODE_DISABLE_MODELS_FETCH="true",
            NO_PROXY="127.0.0.1,localhost",
            OPENCODE_CONFIG_CONTENT=json.dumps(config),
        )
        setup = round(time.monotonic() - started, 3)
        row = bench.run_client(
            exe,
            root,
            env,
            "local/" + study.MODEL,
            study.prompt(c),
            study.LIMIT,
            home,
            arm,
        )
        post = time.monotonic()
        after = bench.fingerprint(root)
        changed = sorted(
            k for k in set(before) | set(after) if before.get(k) != after.get(k)
        )

        def saved(path):
            f = root / path
            return (
                f.read_text(encoding="utf8")
                if f.is_file() and not f.is_symlink() and f.stat().st_size <= 64000
                else ""
            )

        code, tests = saved(c.module + ".py"), saved(bench.TEST)
        receipt = root / ".slopgate/acceptance.json"
        used = any(
            k.startswith("slopgate_") and v == "completed" for k, v in row["tools"]
        )
        row.update(
            ticket=name,
            setup_s=setup,
            profile=profile,
            used=used,
            changed=changed,
            accepted=used
            and receipt.is_file()
            and json.loads(receipt.read_bytes()).get("status") == "PASS",
            saved={"code": code, "tests": tests},
            grade=study.score(c, code, tests, changed),
        )
        row["grading_s"] = round(time.monotonic() - post, 3)
    row["wall_s"] = round(time.monotonic() - started, 3)
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--live", action="store_true")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.out.exists():
        parser.error("choose a new path")
    started = time.monotonic()
    binary = study.sha(bench.BINARY.read_bytes())
    data = {
        "binary_sha256": binary,
        "inputs": inputs(),
        "controls": study.calibrate(),
        "model": "local/" + study.MODEL,
        "seed": study.SEED,
        "plan": study.plan(),
        "timeout": study.LIMIT,
        "rows": [],
        "stop": "controls",
    }

    def save():
        data.update(
            total_s=round(time.monotonic() - started, 2),
            summary=study.summarize(data["rows"]),
        )
        args.out.write_text(json.dumps(data, indent=2) + "\n", encoding="utf8")

    save()
    if not args.live:
        return
    with urllib.request.urlopen(study.URL + "/models", timeout=8) as response:
        if study.MODEL not in [r["id"] for r in json.load(response)["data"]]:
            raise ValueError("missing model")
    exe = bench.opencode_exe()
    data.update(
        client=subprocess.check_output([exe, "--version"], text=True).strip(),
        stop="in_progress",
    )
    for name, arm in data["plan"]:
        if study.sha(bench.BINARY.read_bytes()) != binary or inputs() != data["inputs"]:
            data["stop"]="inputs_changed"
            save()
            raise ValueError("inputs changed")
        row = once(name, arm, exe)
        data["rows"].append(row)
        save()
        print(
            name,
            arm,
            row["profile"],
            row["used"],
            row["accepted"],
            row["problem"],
            row["grade"]["strict"],
            row["elapsed_s"],
            flush=True,
        )
        if row["problem"] not in (None, "timeout"):
            data["stop"] = row["problem"]
            break
    else:
        data["stop"] = "complete"
    save()


if __name__ == "__main__":
    main()
