"""Validate paired repair evidence. --regrade executes trusted local submissions."""

import argparse
import json
from pathlib import Path

import repair_benchmark as study

FOLDER = study.bench.ROOT / "docs/benchmarks/repairs"
HERE = Path(__file__).resolve().parent


def require(test, msg):
    if not test:
        raise ValueError(msg)


def audit(data, regrade=False, routed=False):
    require(
        data["model"] == "local/" + study.MODEL
        and data["seed"] == study.SEED
        and data["timeout"] == study.LIMIT,
        "condition drift",
    )
    if routed:
        import route_trial

        original = route_trial.inputs()
        # The main trial used the base plugin. The warning was a separate follow-up.
        original["install/repair.mjs"] = study.sha(
            study.PLUGIN.with_name("repair-base.mjs").read_bytes()
        )
        require(
            data["inputs"] in (original, route_trial.inputs()),
            "launcher or trial changed",
        )
    else:
        require(
            data["runner_sha256"] == study.sha(Path(study.__file__).read_bytes()),
            "runner changed",
        )
        files = [
            study.PLUGIN,
            HERE / "bench.py",
            HERE / "cases.py",
            HERE / "fresh.py",
            HERE / "hard_cases.py",
        ]
        require(
            data["inputs"] == {p.name: study.sha(p.read_bytes()) for p in files},
            "inputs changed",
        )
    require(
        data["stop"] == "complete"
        and data["plan"]
        == study.plan()
        == [[r["ticket"], r["arm"]] for r in data["rows"]],
        "incomplete or reordered",
    )
    require(
        set(data["controls"]) == set(study.HARD)
        and all(
            c["quality_pass"] and c["killed"] == len(study.HARD[name].mutants)
            for name, c in data["controls"].items()
        ),
        "controls failed",
    )
    if regrade:
        require(study.calibrate() == data["controls"], "controls changed")
    for r in data["rows"]:
        require(
            r["wall_s"] > 0
            and r["setup_s"] >= 0
            and r["grading_s"] >= 0
            and type(r["model_steps"]) is int
            and r["model_steps"] >= 0
            and type(r["accepted"]) is bool,
            "invalid measurement",
        )
        name = r["ticket"]
        case = study.HARD[name]
        g = r["grade"]
        require(
            r["model"] == data["model"]
            and r["prompt_sha256"] == study.sha(study.prompt(case).encode()),
            "different prompt or model",
        )
        require(
            r["elapsed_s"] > 0
            and r["wall_s"] + 0.02 >= r["elapsed_s"] + r["grading_s"] + r["setup_s"],
            "invalid timing",
        )
        require(
            (r["problem"] is None and r["exit"] == 0 and r["model_steps"] > 0)
            or (r["problem"] == "timeout" and r["elapsed_s"] >= study.LIMIT),
            "invalid client status",
        )
        require(
            all(isinstance(v, int) and v >= 0 for v in (r["tokens"] or {}).values()),
            "invalid token count",
        )
        require(
            r["tools"] == [[m["tool"], m["status"]] for m in r["measurements"]]
            and r["tool_output_bytes"]
            == sum(m["output_bytes"] for m in r["measurements"]),
            "tool mismatch",
        )
        require(
            all(
                type(m[k]) is int and m[k] >= 0
                for m in r["measurements"]
                for k in ("error_bytes", "output_bytes")
            ),
            "invalid tool volume",
        )
        if routed:
            assisted = r["arm"] == "mcp"
            used = any(
                name.startswith("slopgate_") and status == "completed"
                for name, status in r["tools"]
            )
            require(
                r["profile"] == ("repair" if assisted else "plain"), "unexpected route"
            )
            require(
                r["used"] == used and (assisted or not used), "incorrect attribution"
            )
            require(not r["accepted"] or used, "missing tool call")
            for tool, status in r["tools"]:
                if status == "completed" and tool.startswith(("slopgate_", "sg_")):
                    require(assisted and tool.startswith("slopgate_"), "tool crossover")
        else:
            for tool, status in r["tools"]:
                if status == "completed":
                    require(
                        tool.startswith("sg_") == (r["arm"] == "mcp"), "tool crossover"
                    )
        require(not r["accepted"] or r["arm"] == "mcp", "invalid receipt")
        scope = r["changed"] == sorted([case.module + ".py", study.bench.TEST])
        checks = g["checks"]
        require(
            len(g["mutations"]) == len(case.mutants) == g["total"]
            and g["killed"] == g["mutations"].count("FAIL"),
            "mutation inflation",
        )
        require(
            set(checks) == {"public", "hidden", "reference", "candidate", "original"}
            and {*checks.values(), *g["mutations"]}
            <= {"PASS", "FAIL", "EMPTY_OR_SKIPPED", "ERROR"},
            "unknown test status",
        )
        functional = checks["public"] == checks["hidden"] == "PASS"
        quality = (
            functional
            and checks["candidate"] == checks["reference"] == "PASS"
            and checks["original"] == "FAIL"
            and g["killed"] == g["total"]
        )
        require(
            g["scope_pass"] == scope
            and g["functional"] == (scope and functional)
            and g["quality_pass"] == quality
            and g["strict"] == (scope and quality),
            "invalid grade",
        )
        if regrade:
            require(
                g
                == study.score(
                    case, r["saved"]["code"], r["saved"]["tests"], r["changed"]
                ),
                f"grade drift in {name} {r['arm']}",
            )
    require(data["summary"] == study.summarize(data["rows"]), "summary mismatch")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--report", type=Path, default=None)
    p.add_argument(
        "--regrade",
        action="store_true",
        help="Execute saved code in fresh temporary directories, trusted artifacts only",
    )
    p.add_argument("--binary", type=Path, default=study.bench.BINARY)
    p.add_argument("--ledger", action="store_true")
    p.add_argument("--routed", action="store_true")
    args = p.parse_args()
    folder = FOLDER.parent / "routing" if args.routed else FOLDER
    args.report = args.report or folder / "paired.json"
    data = json.loads(args.report.read_bytes())
    digest = study.sha(args.binary.read_bytes())
    require(data["binary_sha256"] == digest, "wrong binary")
    if args.ledger:
        ledger = json.loads((folder / "ledger.json").read_bytes())
        require(
            ledger.get("trial_binary_sha256", ledger["binary_sha256"]) == digest,
            "wrong trial digest",
        )
        require(
            ledger["artifacts"]
            == {
                p.name: study.sha(p.read_bytes())
                for p in folder.glob("*.json")
                if p.name != "ledger.json"
            },
            "artifact drift",
        )
        require(
            study.sha(args.report.read_bytes()) == ledger["artifacts"]["paired.json"],
            "wrong report",
        )
    audit(data, args.regrade, args.routed)
    print("Verified", len(data["rows"]), "attempts. Regraded", args.regrade)


if __name__ == "__main__":
    main()
