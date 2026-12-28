"""Build a private, unsigned offline candidate bundle using the tested executable."""

import argparse
import hashlib
import json
from statistics import median
import subprocess as sp
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = ROOT / "docs/benchmarks/implementation"


def sha(content):
    return hashlib.sha256(content).hexdigest()


def check_candidate(evidence, digest, ledger):
    def report(name):
        filename = name + ".json"
        if filename not in ledger["artifacts"]:
            raise ValueError("missing candidate report: " + name)
        data = json.loads((evidence / filename).read_bytes())
        if data["binary_sha256"] != digest:
            raise ValueError("wrong candidate executable: " + name)
        return data

    kind = evidence.name
    if kind == "rc2":
        client = report("client")
        required = ("node", "scoped", "rc2", "generalization", "recovery", "bridge", "suggestions")
        if client["exits"] != dict.fromkeys(required, 0) or client["node_passed"] < 87:
            raise ValueError("incomplete scoped checks")
        for name in ("staging", "system-temp"):
            runs = report(name)["results"]
            if ([r["files"] for r in runs] != [2, 100, 1000]
                    or any(len(r["runs"]) != 5 or r["median"]["patch_ms"] !=
                           median(sample["patch_ms"] for sample in r["runs"]) for r in runs)):
                raise ValueError("incomplete staging checks")
            if name == "staging" and (runs[1]["median"]["patch_ms"] >= 3000
                                      or runs[2]["median"]["patch_ms"] >= 15000):
                raise ValueError("staging performance target missed")
        cache = report("scale")["results"]
        if (not {300, 10000}.issubset(r["files"] for r in cache)
                or not all(r["parity"] and r["cache_bytes"] > 0 and r["shards"] > 0 for r in cache)):
            raise ValueError("incomplete cache checks")
        latency = report("latency")
        if latency["files"] != 10000 or not latency["invalidated"] or latency["partial_static_gate"]["status"] != "PASS":
            raise ValueError("incomplete latency checks")
        tools = report("discovery")["clients"]
        if any(tools[name]["tools"] != 10 or tools[name]["patch_bytes"] >= 4600 for name in ("OpenCode","Codex")):
            raise ValueError("compact schema regression")
        if not {"scoped_run.py", "opencode-v2/scoped.js", "opencode-v2/state.js"}.issubset(ledger["launcher_sha256"]):
            raise ValueError("missing scoped client hashes")
        rust = report("rust")
        if (sum(rust["passed_by_group"]) < 143 or rust["format"] != "PASS"
                or rust["clippy"] != "PASS" or rust["panic_check"] != "PASS"):
            raise ValueError("incomplete Rust checks")
        local = report("local")
        pairs = {(r["case"], r["arm"]) for r in local["rows"]}
        if (len(local["rows"]) != 8 or len(pairs) != 8 or
                {c for c,a in pairs if a == "scoped"} != {c for c,a in pairs if a == "native"} or
                {a for _,a in pairs} != {"native", "scoped"} or
                local["script_sha256"] != ledger["source_sha256"]["tests/live/rc2_local.py"] or
                local["evaluator_sha256"] != ledger["source_sha256"]["tests/live/rc2_math.py"]):
            raise ValueError("incomplete paired client pilot")
        kind = "behavior"
    checks = report("validation")
    if not (checks["complete"] and checks["status"] == "PASS"
            and len(checks["results"]) == 8
            and all(r["status"] == "PASS" for r in checks["results"])):
        raise ValueError("incomplete release validation")
    clients = report("automatic")
    if (len(clients["profiles"]) != 12 or len(clients["repairs"]) != 4
            or not all(r["discovery_and_resources"] for r in clients["profiles"])
            or not all(r["status"] == "PASS" for r in clients["profiles"] + clients["repairs"])):
        raise ValueError("incomplete client checks")
    controls = report("completion")["rows"]
    expected = {(lang, mode) for lang in ("python", "node", "go", "cargo", "java")
                for mode in ("broken", "unchanged", "vacuous")}
    if ({(r["language"], r["mode"]) for r in controls} != expected
            or any(r["accepted"] or r["status"] not in ("FAIL", "UNVERIFIED") for r in controls)):
        raise ValueError("completion control failed")
    replay = report("replay")["rejected"]
    if set(replay) != {"skip", "crash", "changed_ids", "unstable"} or set(replay.values()) != {"UNVERIFIED"}:
        raise ValueError("incomplete replay checks")
    if report("assistance")["calls"] != 45:
        raise ValueError("incomplete assistance checks")
    if kind == "behavior":
        groups = ("public", "contract", "negative", "graph", "unstable", "budget", "javascript")
        if report("behavior")["checks"] != dict.fromkeys(groups, "PASS"):
            raise ValueError("incomplete behavioral controls")
    if kind in ("specialists", "review", "behavior"):
        if report("automation")["checks"].get("projects") != "PASS":
            raise ValueError("project automation failed")
        if "rust.json" not in ledger["artifacts"]:
            raise ValueError("missing Rust tests")
        rust = json.loads((evidence / "rust.json").read_bytes())
        if rust["exit"] or rust["failed"] or sum(rust["passed_by_group"]) < (131 if kind == "behavior" else 128):
            raise ValueError("incomplete Rust tests")
        trial = report("specialists")
        languages = {"py", "js"}
        if trial["health"] != "PASS" or trial["callers"] != "PASS" or trial["lifecycle"] < 7:
            raise ValueError("incomplete specialist probes")
        challenges = trial["challenges"]
        if ({c["language"] for c in challenges} != languages or
                any(c["weak"]["status"] != "WEAK" or not c["weak"]["survivors"]
                    or c["strong"]["status"] != "DETECTED" or c["strong"]["survivors"]
                    for c in challenges)):
            raise ValueError("challenge regression")
        rows = trial["rows"]
        cases = {r["case"] for r in rows}
        expected = {(lang, case, ok) for lang in languages for case in cases for ok in (True, False)}
        if (len(rows) != 62 or len(cases) != 15 or
                {(r["language"], r["case"], r["correct"]) for r in rows if not r["wrong_id"]} != expected
                or {r["language"] for r in rows if r["wrong_id"] and r["correct"]} != languages):
            raise ValueError("missing acceptance trials")
        for row in rows:
            status = "UNVERIFIED" if row["wrong_id"] else "PASS" if row["correct"] else "FAIL"
            if not row["public_pass"] or row["independent"] != status or row["accepted"] != (status == "PASS"):
                raise ValueError("acceptance regression")
    if kind in ("project", "specialists", "review", "behavior"):
        groups = report("project")["checks"]
        project_checks = ("reviews", "contracts", "dependencies", "layout", "recovery")
        if evidence.name == "rc2":
            project_checks += ("guidance", "focused_repair", "repair_preview", "coordinated_repair")
        if groups != dict.fromkeys(project_checks, "PASS"):
            raise ValueError("project checks incomplete")
        if "cost.json" not in ledger["artifacts"]:
            raise ValueError("missing cost report")
        cost = json.loads((evidence / "cost.json").read_bytes())["candidate"]
        if cost["binary_sha256"] != digest or len(cost["runs"]) != 2:
            raise ValueError("cost checks incomplete")
        if kind in ("review", "behavior"):
            for run in cost["runs"]:
                first, second, third = run["failure_bytes"]
                if max(second, third) >= first or min(run["warm_probe_ms"], run["first_probe_ms"]) < 0:
                    raise ValueError("incomplete repeat-probe or recovery evidence")
        for name, expected_hash in ledger["source_sha256"].items():
            if sha((ROOT / name).read_bytes()) != expected_hash:
                raise ValueError("source changed after validation: " + name)
        return
    rows = report("paired-gate")["rows"]
    if len(rows) != 60 or any(r["with_second_example"] != r["hidden"] for r in rows):
        raise ValueError("second-example regression")
    for name in ("qwen4", "qwen-small"):
        trial = report(name)
        if (len(trial["rows"]) != 30 or trial["script_sha256"] != sha(
                (ROOT / "tests/paired_review.py").read_bytes())):
            raise ValueError("incomplete review trial or changed fixtures")


def build(binary, metadata, evidence=EVIDENCE):
    raw = binary.read_bytes()
    digest = sha(raw)
    ledger = json.loads((evidence / "ledger.json").read_text())
    if ledger["binary_sha256"] != digest:
        raise ValueError("the tested and selected binaries differ")
    for name, expected in ledger["artifacts"].items():
        if sha((evidence / name).read_bytes()) != expected:
            raise ValueError("evidence digest changed: " + name)
    if evidence.name in ("project", "compatibility", "specialists", "review", "behavior", "rc2"):
        check_candidate(evidence, digest, ledger)
    if "trial_binary_sha256" in ledger:
        if (
            json.loads((evidence / "paired.json").read_bytes())["binary_sha256"]
            != ledger["trial_binary_sha256"]
        ):
            raise ValueError("wrong measured binary")
        if (
            json.loads((evidence / "final-checks.json").read_bytes())["binary_sha256"]
            != digest
        ):
            raise ValueError("wrong final checks")
    if "assistance.json" in ledger["artifacts"]:
        report = json.loads((evidence / "assistance.json").read_bytes())
        if (
            report["binary_sha256"] != digest
            or not report["alternating_reads_and_edit_reset"]
        ):
            raise ValueError("wrong assistance executable or missing retry checks")
    if "quality.json" in ledger["artifacts"]:
        trial = json.loads((evidence / "quality.json").read_bytes())
        if (
            trial["binary_sha256"] != digest
            or trial["stop"] != "complete"
            or len(trial["rows"]) != 8
        ):
            raise ValueError("incomplete quality trial or wrong executable")
    if "launcher_sha256" in ledger:
        for name, expected in ledger["launcher_sha256"].items():
            if sha((ROOT / "install" / name).read_bytes()) != expected:
                raise ValueError("launcher drift: " + name)
    target = ROOT / "dist" / ("slopgate-windows-x64-" + digest[:12] + ".zip")
    target.parent.mkdir(exist_ok=True)
    files = {"slopgate.exe": raw, "Cargo.lock": (ROOT / "Cargo.lock").read_bytes()}
    for launcher in (
        "opencode.py",
        "scoped_run.py",
        "OpenCode.cmd",
        "opencode-v2/index.js",
        "opencode-v2/impact.js",
        "opencode-v2/examples.js",
        "opencode-v2/suggestions.js",
        "opencode-v2/ordered.js",
        "opencode-v2/scoped.js",
        "opencode-v2/state.js",
        "slopgate_examples.py",
        "slopgate_sequences.py",
        "behavior_cases.py",
        "slopgate.mjs",
        "repair.mjs",
        "repair-base.mjs",
        "repair-recovery.mjs",
        "loop.mjs",
    ):
        files[launcher] = (ROOT / "install" / launcher).read_bytes()
    for filename in (
        "CAPABILITIES.md",
        "PRIORITIES.md",
        "AUTOMATION.md",
        "IMPLEMENTATION_STATUS.md",
        "POLICY.md",
        "SCOPED_REPAIR.md",
        "SCOPED_RUN_REVIEW.md",
        "THREAT_MODEL.md",
    ):
        files["docs/" + filename] = (ROOT / "docs" / filename).read_bytes()
    for filename in ("README.md", "ledger.json", *ledger["artifacts"]):
        path = evidence / filename
        files[path.relative_to(ROOT).as_posix()] = path.read_bytes()
    packages = []
    lock = tomllib.loads(files["Cargo.lock"].decode())
    checksums = {(d["name"], d["version"]): d.get("checksum") for d in lock["package"]}
    for dep in sorted(metadata["packages"], key=lambda d: d["id"]):
        if dep["name"] == "slopgate":
            continue
        loc = Path(dep["manifest_path"]).parent
        license_files = []
        for file in sorted(loc.iterdir()):
            if file.is_file() and file.name.lower().startswith(
                ("license", "copying", "notice", "copyright")
            ):
                key = "notices/" + dep["name"] + "-" + dep["version"] + "/" + file.name
                files[key] = file.read_bytes()
                license_files.append(key)
        packages.append(
            {
                "name": dep["name"],
                "version": dep["version"],
                "repository": dep["repository"],
                "license": dep["license"],
                "notices": license_files,
                "crate_sha256": checksums[dep["name"], dep["version"]],
            }
        )
    files["dependencies.json"] = (json.dumps(packages, indent=2) + "\n").encode()
    files["README.txt"] = b"""SlopGate private Windows x64 candidate
Extract to a new directory. Keep the executable separate from active client installations.
For one OpenCode session, double-click OpenCode.cmd and select a trusted project.
This uses built-in Windows PowerShell and needs the OpenCode CLI on PATH.
The launcher supplies configuration for one session. No MCP settings file is edited.
For a command-line alternative, run python -I opencode.py PROJECT.
For existing registrations, start the updated server through your normal client instead.
Run slopgate.exe --json self-test in a disposable directory with Git on PATH.
For MCP, use the full executable path and arguments --root PROJECT serve.
The server chooses a presentation automatically. See docs/AUTOMATION.md.
OpenCode uses compact text. Unrecognized clients keep structured output and all tools.
The launcher uses native tools for a single source file outside Git. Use --general to keep MCP tools.
Small Python projects with one approved command can select repair mode. Use --repair to request it.
The repair profile retains native tools and permissions.
Review docs/IMPLEMENTATION_STATUS.md and docs/THREAT_MODEL.md in the source checkout for scope and limits.
This is an unsigned local test bundle. Some source links refer to the full workspace.
The inventory lists Cargo packages for the target, including build dependencies.
Available root license files are included. Review missing notices, source obligations and signing before redistribution.
"""
    files["SHA256SUMS"] = "".join(
        f"{sha(data)}  {file}\n" for file, data in sorted(files.items())
    ).encode()
    with zipfile.ZipFile(
        target, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=6
    ) as z:
        for key, data in sorted(files.items()):
            item = zipfile.ZipInfo(key, (2026, 12, 18, 0, 0, 0))
            item.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(item, data)
    with zipfile.ZipFile(target) as z:
        for key, expected in files.items():
            if z.read(key) != expected:
                raise ValueError("bundle content mismatch")
    target.with_suffix(".zip.sha256").write_text(
        f"{sha(target.read_bytes())}  {target.name}\n"
    )
    print(
        target.name,
        len(packages),
        "packages",
        sum(not p["notices"] for p in packages),
        "without root notices",
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary", type=Path, default=ROOT / "target/release/slopgate.exe"
    )
    candidate = parser.add_mutually_exclusive_group()
    candidate.add_argument("--rc2", action="store_true", help="Use the scoped RC2 performance and verification evidence")
    candidate.add_argument("--behavior", action="store_true", help="Use frozen behavior and knockout evidence")
    candidate.add_argument("--review", action="store_true", help="Use the current review and recovery evidence")
    candidate.add_argument("--specialists", action="store_true", help="Use independent acceptance evidence")
    candidate.add_argument("--project", action="store_true", help="Use project assistance evidence")
    candidate.add_argument("--compatibility", action="store_true", help="Use client and completion evidence")
    candidate.add_argument(
        "--assistance", action="store_true", help="Use domain and research checks"
    )
    candidate.add_argument(
        "--quality", action="store_true", help="Use assisted quality trial evidence"
    )
    candidate.add_argument(
        "--routing", action="store_true", help="Use automatic launcher trial evidence"
    )
    candidate.add_argument(
        "--repairs", action="store_true", help="Use verified repair candidate ledger"
    )
    candidate.add_argument(
        "--compact", action="store_true", help="Use compact editing ledger"
    )
    candidate.add_argument(
        "--retest", action="store_true", help="Use the command-aware candidate ledger"
    )
    args = parser.parse_args()
    metadata = json.loads(
        sp.check_output(
            [
                "cargo",
                "metadata",
                "--locked",
                "--offline",
                "--filter-platform",
                "x86_64-pc-windows-msvc" if args.rc2 else "x86_64-pc-windows-gnu",
                "--format-version",
                "1",
            ],
            cwd=ROOT,
        )
    )
    build(
        args.binary,
        metadata,
        ROOT / "docs/benchmarks/rc2"
        if args.rc2
        else ROOT / "docs/benchmarks/behavior"
        if args.behavior
        else ROOT / "docs/benchmarks/review"
        if args.review
        else ROOT / "docs/benchmarks/specialists"
        if args.specialists
        else ROOT / "docs/benchmarks/project"
        if args.project
        else ROOT / "docs/benchmarks/compatibility"
        if args.compatibility
        else ROOT / "docs/benchmarks/assistance"
        if args.assistance
        else ROOT / "docs/benchmarks/quality"
        if args.quality
        else ROOT / "docs/benchmarks/routing"
        if args.routing
        else ROOT / "docs/benchmarks/repairs"
        if args.repairs
        else ROOT / "docs/benchmarks/pilot/compact"
        if args.compact
        else ROOT / "docs/benchmarks/pilot/retest"
        if args.retest
        else EVIDENCE,
    )
