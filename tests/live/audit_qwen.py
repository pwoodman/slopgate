"""Check the Qwen comparison against its saved hashes and regrade in WASI only."""

import argparse
import gzip
import json
import random
from pathlib import Path

import humaneval_pilot as he

PUBLISHED = he.bench.ROOT / "docs/benchmarks/pilot"


def require(ok, msg):
    if not ok:
        raise ValueError(msg)


def validate(run, expected, only):
    require(
        run["model"] == "local/" + he.LOCAL_ID
        and run["endpoint"] == he.LOCAL_URL
        and run["live"],
        "wrong endpoint",
    )
    require(run.get("mcp_only", False) == only, "wrong condition")
    if only:
        require(run["exposed"] == ["inspect", "patch_exact"], "wrong tool exposure")
    elif "exposed" in run:
        require(
            run["exposed"] == ["inspect", "begin_task", "patch_exact", "verify_slop"],
            "wrong tool exposure",
        )
    plan = [
        [task, ({"plain": "mcp", "mcp": "plain"}[arm] if only else arm)]
        for task, arm in expected
    ]
    require(run["plan"] == plan and run["controls"] == 12, "unexpected workload")
    require(
        run["stop"] == "complete"
        and [[r["task"], r["arm"]] for r in run["rows"]] == plan,
        "missing trial",
    )
    require(len({r["prompt_sha256"] for r in run["rows"]}) == 1, "prompt drift")
    require(
        all(
            r["prompt_sha256"]
            == "77e9108a3d43b98102688f751834070cb650a92bcbd72045f14c7152e00fbdd8"
            for r in run["rows"]
        ),
        "unexpected prompt",
    )
    require(he.summary(run) == run["summary"], "summary mismatch")
    for r in run["rows"]:
        require(
            r["elapsed_s"] > 0 and r["model_steps"] >= 0,
            "invalid duration or step count",
        )
        require(
            (r["problem"] == "timeout" and r["elapsed_s"] >= 120)
            or (r["problem"] is None and r["exit"] == 0 and r["model_steps"] > 0),
            "incorrect completion",
        )
        require(
            len(r["candidate_sha256"]) == 64 and len(r["prompt_sha256"]) == 64,
            "missing hash",
        )
        used = any(
            name.startswith("sg_") and state == "completed"
            for name, state in r["tools"]
        )
        require(
            used == r["used_mcp"] and not (used and r["arm"] == "plain"),
            "wrong tool attribution",
        )
        if r["arm"] == "plain":
            require(
                not any(t.startswith("sg_") for t, _ in r["tools"]), "MCP in control"
            )
        if only and r["arm"] == "mcp" and r["passed"]:
            require(
                ["sg_patch_exact", "completed"] in r["tools"],
                "successful edit not attributed",
            )
        if only and r["arm"] == "mcp":
            require(
                all(
                    name in {"sg_inspect", "sg_patch_exact"} or status != "completed"
                    for name, status in r["tools"]
                ),
                "unexpected native tool",
            )
        require(
            r["tool_output_bytes"] == sum(v["output_bytes"] for v in r["measurements"]),
            "incorrect byte count",
        )
        require(
            [[v["tool"], v["status"]] for v in r["measurements"]] == r["tools"],
            "tool trace drift",
        )
        require(
            isinstance(r["passed"], bool)
            and (not r["passed"] or (r["exit"] == 0 and not r["problem"])),
            "false pass",
        )


def main():
    arg = argparse.ArgumentParser()
    arg.add_argument(
        "--local",
        type=Path,
        help="prepare regrade data using saved .candidates directory and report",
    )
    arg.add_argument("--direct", action="store_true")
    arg.add_argument(
        "--retest", action="store_true", help="Audit the command-aware build"
    )
    arg.add_argument(
        "--holdout", action="store_true", help="Audit the separate held-out sample"
    )
    arg.add_argument(
        "--compact", action="store_true", help="Audit the compact edit build"
    )
    arg.add_argument("--fresh", action="store_true", help="Use the new 12-task sample")
    arg.add_argument("--coordinated", action="store_true")
    args = arg.parse_args()
    if args.fresh and (not args.compact or args.holdout):
        arg.error("--fresh requires --compact and excludes --holdout")
    if args.compact:
        args.retest = True
    if args.holdout and not args.retest:
        arg.error("--holdout requires --retest")
    label = "direct" if args.direct else "optional"
    folder = PUBLISHED / "retest" if args.retest else PUBLISHED
    if args.compact:
        folder = PUBLISHED / "compact"
    if args.coordinated:
        if args.retest or args.fresh or args.direct or args.holdout:
            arg.error("coordinated mode uses the original optional sample only")
        folder = PUBLISHED.parent / "repairs"
    prefix = "fresh-" if args.fresh else "holdout-" if args.holdout else ""
    control = json.loads((folder / f"{prefix}control.json").read_bytes())
    report_path = folder / f"qwen-{prefix}{label}.json"
    run = json.loads((args.local or report_path).read_bytes())
    require(run["binary_sha256"] == control["binary_sha256"], "wrong binary")
    if args.coordinated:
        require(
            run["coordinated"]
            and run["plugin_sha256"]
            == he.sha((he.bench.ROOT / "install/slopgate.mjs").read_bytes()),
            "plugin changed",
        )
        require(run["runner_sha256"] == control["runner_sha256"], "runner changed")
        require(
            control["coordinated"]
            and not run["fresh"]
            and run["runner_sha256"]
            == he.sha(
                Path(he.__file__).read_bytes() + Path(he.bench.__file__).read_bytes()
            )
            and all(
                r.get("read_transforms")
                and all(
                    type(event.get("changed")) is int
                    and event["changed"] >= 0
                    and type(event.get("saved")) is int
                    for event in r["read_transforms"]
                )
                for r in run["rows"]
                if r["arm"] == "mcp"
            ),
            "missing plugin observations",
        )
    if args.compact:
        require(run["fresh"] == control["fresh"] == args.fresh, "wrong fresh sample")
    if args.retest or args.coordinated:
        require(run["holdout"] == control["holdout"] == args.holdout, "wrong sample")
        require(run["runner_sha256"] == control["runner_sha256"], "different runner")
        require(
            run["client"] == "1.19.6" and "exposed" in run,
            "wrong client or missing tools",
        )
        validation = json.loads((folder / "validation.json").read_bytes())
        require(
            validation["binary_sha256"] == run["binary_sha256"]
            and validation["complete"]
            and validation["status"] == "PASS",
            "different or unvalidated binary",
        )
    validate(run, control["plan"], args.direct)
    tasks = {
        r["task_id"]: r
        for r in map(
            json.loads,
            gzip.decompress(
                he.asset(
                    he.DATA,
                    "b796127e635a67f93fb35c04f4cb03cf06f38c8072ee7cee8833d7bee06979ef",
                )
            ).splitlines(),
        )
    }
    ids = sorted(tasks, key=lambda task: he.sha(("sg-v1:" + task).encode()))
    rng = random.Random(20261218)
    expected = []
    grade = he.grader(prompt_helpers=True) if args.fresh else he.grader()
    start = 24 if args.fresh else 12 if args.holdout else 0
    for task_id in ids[start : start + 12]:
        arms = ["plain", "mcp"]
        rng.shuffle(arms)
        expected.extend([task_id, arm] for arm in arms)
        task = tasks[task_id]
        require(
            grade(task, task["prompt"] + task["canonical_solution"])
            and not grade(task, task["prompt"]),
            "grader calibration failed",
        )
    require(expected == control["plan"], "control plan mismatch")
    for row in run["rows"]:
        task = tasks[row["task"]]
        if args.local:
            filename = row["task"].replace("/", "-") + "-" + row["arm"] + ".txt"
            data = (args.local.with_suffix(".candidates") / filename).read_bytes()
            answer = data.decode()
            prefix = 0
            for x, y in zip(answer, task["prompt"]):
                if x != y:
                    break
                prefix += 1
            row["saved_edit"] = {"prefix_chars": prefix, "suffix": answer[prefix:]}
        edit = row["saved_edit"]
        candidate = task["prompt"][: edit["prefix_chars"]] + edit["suffix"]
        require(
            he.sha(candidate.encode()) == row["candidate_sha256"], "candidate mismatch"
        )
        passed = grade(task, candidate)
        if args.local:
            row["saved_code_passed"] = passed
        require(row["saved_code_passed"] == passed, "saved-code grade mismatch")
        require((not row["problem"] and passed) == row["passed"], "regrade drift")
    if args.local:
        with report_path.open("x", encoding="utf8") as handle:
            handle.write(json.dumps(run, indent=2) + "\n")
    print(label, len(run["rows"]), "regraded", run["summary"])


if __name__ == "__main__":
    main()
