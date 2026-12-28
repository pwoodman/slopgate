"""One explicitly post-hoc repair repeat with the recovery plugin installed."""

import argparse
import json
import subprocess
from pathlib import Path

import bench
import route_trial as trial
from audit_repairs import require

study = trial.study


def main():
    p = argparse.ArgumentParser(description=__doc__)
    group = p.add_mutually_exclusive_group(required=True)
    group.add_argument("--live", action="store_true")
    group.add_argument(
        "--regrade",
        action="store_true",
        help="Execute saved code from trusted reports only",
    )
    p.add_argument("--report", type=Path, required=True)
    p.add_argument("--binary", type=Path, default=bench.BINARY)
    p.add_argument(
        "--ticket", choices=["inventory", "retry_after"], default="inventory"
    )
    args = p.parse_args()
    bench.BINARY = args.binary.resolve(strict=True)
    inputs = trial.inputs()
    for file in ("repair-base.mjs", "loop.mjs"):
        inputs["install/" + file] = study.sha(
            (bench.ROOT / "install" / file).read_bytes()
        )
    inputs["tests/live/route_followup.py"] = study.sha(Path(__file__).read_bytes())
    inputs["install/repair-recovery.mjs"] = study.sha(
        (bench.ROOT / "install/repair-recovery.mjs").read_bytes()
    )
    binary = study.sha(bench.BINARY.read_bytes())
    if args.live:
        if args.report.exists():
            p.error("use a fresh path")
        exe = bench.opencode_exe()
        data = {
            "binary_sha256": binary,
            "inputs": inputs,
            "client": subprocess.check_output([exe, "--version"], text=True).strip(),
            "post_hoc": True,
            "row": trial.once(args.ticket, "mcp", exe),
        }
        with args.report.open("x", encoding="utf8") as f:
            json.dump(data, f, indent=2)
    else:
        data = json.loads(args.report.read_bytes())
    prior = inputs.copy()
    prior["install/repair.mjs"] = prior.pop("install/repair-recovery.mjs")
    prior["tests/live/route_followup.py"] = study.sha(
        Path(__file__).with_name("route_followup_v1.py").read_bytes()
    )
    require(
        data["binary_sha256"] == binary and data["inputs"] in (inputs, prior),
        "input drift",
    )
    r = data["row"]
    c = study.HARD[args.ticket]
    require(
        r["ticket"] == args.ticket
        and r["arm"] == "mcp"
        and r["profile"] == "repair"
        and r["model"] == "local/" + study.MODEL
        and r["prompt_sha256"] == study.sha(study.prompt(c).encode()),
        "condition drift",
    )
    if args.regrade:
        require(
            study.score(c, r["saved"]["code"], r["saved"]["tests"], r["changed"])
            == r["grade"],
            "grade drift",
        )
    print(
        r["problem"],
        r["used"],
        r["accepted"],
        r["grade"]["strict"],
        r["elapsed_s"],
        r["model_steps"],
    )


if __name__ == "__main__":
    main()
