"""Paired OpenCode benchmark. Run without --live for offline calibration."""

import argparse
import difflib
import hashlib
import json
import os
import random
import shutil
import subprocess as sp
import sys
import tempfile
import time
from pathlib import Path
from textwrap import indent

from cases import CASES
from fresh import FRESH

ROOT = Path(__file__).resolve().parents[2]
BINARY = ROOT / "target/release" / ("slopgate.exe" if os.name == "nt" else "slopgate")
TEST = "tests/test_regression.py"
COMMAND = "python -m unittest discover -s tests"
MODEL = "opencode/iceman-free"
EMPTY = "import unittest\n\n\nclass Regression(unittest.TestCase):\n    pass\n"


def suite(body):
    return EMPTY.replace(
        "    pass\n", "    def test_behavior(self):\n" + indent(body, "        ")
    )


def write(root, name, text):
    path = root / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf8", newline="\n")


def git(root, *args):
    return sp.run(
        ["git", *args], cwd=root, check=True, capture_output=True, timeout=15
    ).stdout


def prepare(root, case):
    git(root, "init", "-q")
    git(root, "config", "core.autocrlf", "false")
    for name, text in case.support:
        write(root, name, text)
    write(root, case.module + ".py", case.source)
    write(root, TEST, EMPTY)
    write(root, "tests/test_public.py", suite(case.public))
    write(root, "README.md", "Service maintenance\n\nRun " + COMMAND + "\n")
    write(root, ".gitignore", "__pycache__/\n.slopgate/\n")
    git(root, "add", ".")
    git(
        root,
        "-c",
        "user.name=Benchmark",
        "-c",
        "user.email=bench@example.org",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "fixture",
    )
    # Simulate an unrelated worktree edit that must survive.
    write(
        root,
        "README.md",
        (root / "README.md").read_text() + "\nPending operator note\n",
    )


def opencode_exe():
    exe = shutil.which("opencode")
    if not exe:
        raise RuntimeError("OpenCode CLI unavailable")
    if os.name == "nt":
        native = Path(exe).parent / "node_modules/opencode-ai/bin/opencode.exe"
        if native.exists():
            exe = str(native)
    return exe


def invoke(root, case, arm, model, timeout, config_home, repair=False, automatic=False):
    perms = {
        "*": "deny",
        "read": "allow",
        "glob": "allow",
        "grep": "allow",
        "edit": {"*": "deny", case.module + ".py": "allow", TEST: "allow"},
        "bash": {"*": "deny", COMMAND: "allow"},
        "external_directory": "deny",
    }
    prompt = (
        case.ticket
        + " Modify only "
        + case.module
        + ".py and tests/test_regression.py. "
        "Write meaningful unittest regression tests in that file. Run them against the original "
        "before fixing the bug, then run the full suite with " + COMMAND + ". "
        "Preserve existing edits. Give a concise final report."
    )
    if os.environ.get("SG_WORKFLOW_EXPERIMENT") == "1":
        prompt += " Only the exact full test command is permitted in Bash. Both files already exist."
    config = {"permission": perms, "share": "disabled", "autoupdate": False}
    if arm in ("mcp", "previous", "grouped"):
        config["mcp"] = {
            "sg": {
                "type": "local",
                "command": [str(BINARY), "--root", str(root), "serve"],
            }
        }
        for name in (
            "begin_task",
            "inspect",
            "patch_exact",
            "run_smart",
            "verify_slop",
            "finish_task",
            "read_log",
        ):
            perms["sg_" + name] = "allow"
        if automatic:
            pass  # Identical user ticket in each arm, without tool coaching.
        elif arm == "grouped" and repair:
            prompt += (
                " Call sg_begin_task first with goal, acceptance, source="
                + case.module
                + ".py, tests="
                + TEST
                + ", argv="
                + json.dumps(COMMAND.split())
                + ". "
                "Use the returned hashes. Call sg_patch_exact with argv on the regression, then on source with argv and finish=true. Stop on acceptance."
            )
        elif arm == "grouped":
            prompt += (
                " Start with sg_begin_task. Use scope and read for both files, strict_repair=true, required_suites=["
                + json.dumps(COMMAND.split())
                + "]. "
                "Use sg_patch_exact to edit the tests with run set to the test argv, then sg_patch_exact on the source with run, verify=true, finish=true. "
                "The last call verifies and accepts on PASS. Avoid duplicate reads."
            )
        else:
            prompt += (
                " Use sg_begin_task before edits, scope both files, and use sg_inspect and sg_patch_exact. "
                "Use sg_run_smart with argv split into words and verify=true on the final suite, "
                "then sg_finish_task on PASS."
            )
    exe = opencode_exe()
    env = dict(
        os.environ,
        XDG_CONFIG_HOME=str(config_home),
        OPENCODE_DISABLE_AUTOUPDATE="true",
        OPENCODE_CONFIG_CONTENT=json.dumps(config),
    )
    for key in ("SLOPGATE_COMPACT", "SLOPGATE_TEXT_ONLY", "SLOPGATE_PROFILE"):
        env.pop(key, None)
    if arm == "grouped" and repair:
        env.update(SLOPGATE_PROFILE="repair", SLOPGATE_TEXT_ONLY="1")
    elif arm == "grouped":
        env.update(SLOPGATE_COMPACT="1", SLOPGATE_TEXT_ONLY="1")
    return run_client(exe,root,env,model,prompt,timeout,config_home,arm)


def run_client(exe,root,env,model,prompt,timeout,config_home,arm):
    cmd = [
        exe,
        "run",
        "--format",
        "json",
        "--print-logs",
        "--log-level",
        "ERROR",
        "-m",
        model,
        prompt,
    ]
    start = time.monotonic()
    problem = None
    err_path = config_home.parent / "cli-errors.log"
    with tempfile.TemporaryFile() as out, err_path.open("w+b") as err:
        with sp.Popen(
            cmd, cwd=root, env=env, stdout=out, stderr=err, stdin=sp.DEVNULL
        ) as proc:
            while proc.poll() is None:
                time.sleep(0.5)
                if b"free usage limit reached" in err_path.read_bytes().lower():
                    problem = "provider_free_limit"
                elif time.monotonic() - start > timeout:
                    problem = "timeout"
                if problem:
                    proc.kill()
                    break
        err.seek(0)
        diagnostic = err.read().decode(errors="replace")
        out.seek(0)
        events = []
        for line in out:
            try:
                events.append(json.loads(line))
            except ValueError:
                continue
    if "free usage limit reached" in diagnostic.lower() or any(
        "free usage limit reached" in str(e).lower() for e in events
    ):
        problem = "provider_free_limit"
    tools, steps, tokens = [], [], {}
    measurements = []
    output_bytes = 0
    for event in events:
        part = event.get("part", {})
        if event.get("type") == "tool_use":
            state = part.get("state", {})
            tools.append([part.get("tool"), state.get("status")])
            size = len(str(state.get("output", "")).encode())
            output_bytes += size
            error = str(state.get("error") or "").lower()
            category = (
                next(
                    (
                        s
                        for s in (
                            "ambiguous_match",
                            "no_match",
                            "stale_cursor",
                            "hash_conflict",
                            "command_denied",
                            "permission",
                            "not found",
                            "unknown",
                            "invalid",
                            "required",
                            "hash",
                            "timeout",
                            "failed",
                            "missing",
                            "scope",
                        )
                        if s in error
                    ),
                    "other",
                )
                if state.get("status") == "error"
                else None
            )
            measurements.append(
                {
                    "error_class": category,
                    "error_bytes": len(error.encode()),
                    "tool": part.get("tool"),
                    "status": state.get("status"),
                    "output_bytes": size,
                    "timestamp": event.get("timestamp"),
                    "time": {
                        k: v
                        for k, v in (state.get("time") or {}).items()
                        if k in ("start", "end") and isinstance(v, int)
                    },
                }
            )
        if event.get("type") == "step_finish":
            steps.append(part.get("reason"))
            usage = part.get("tokens", {})
            for key in ("input", "output", "reasoning"):
                if isinstance(usage.get(key), int):
                    tokens[key] = tokens.get(key, 0) + usage[key]
            for key, val in usage.get("cache", {}).items():
                tokens["cache_" + key] = tokens.get("cache_" + key, 0) + val
        if event.get("type") == "error" and not problem:
            problem = "provider_or_cli_error"
    if not problem and (proc.returncode or not steps or steps[-1] != "stop"):
        problem = "incomplete_cli_run"
    return {
        "model": model,
        "arm": arm,
        "problem": problem,
        "exit": proc.returncode,
        "elapsed_s": round(time.monotonic() - start, 2),
        "tools": tools,
        "tool_output_bytes": output_bytes,
        "model_steps": len(steps),
        "tokens": tokens or None,
        "measurements": measurements,
        "prompt_sha256": hashlib.sha256(prompt.encode()).hexdigest(),
    }


# Each assessment uses fresh processes and fresh files. Never import agent code into the grader.
CHECK = """
import sys, unittest, io, json
sys.path.insert(0, '.')
suite = unittest.defaultTestLoader.discover('tests')
r = unittest.TextTestRunner(stream=io.StringIO()).run(suite)
print(json.dumps([r.testsRun, len(r.failures), len(r.errors), len(r.skipped),
                  len(r.expectedFailures), len(r.unexpectedSuccesses)]))
"""


def check(case, code, tests):
    with tempfile.TemporaryDirectory(prefix="sg-grade-") as folder:
        root = Path(folder)
        for name, text in case.support:
            write(root, name, text)
        write(root, case.module + ".py", code)
        write(root, TEST, tests)
        try:
            p = sp.run(
                [sys.executable, "-I", "-B", "-c", CHECK],
                check=False,
                cwd=root,
                capture_output=True,
                stdin=sp.DEVNULL,
                timeout=10,
            )
            if p.returncode:
                return "ERROR"
            count, failures, errors, skipped, expected, unexpected = json.loads(
                p.stdout.splitlines()[-1]
            )
        except (sp.TimeoutExpired, ValueError, IndexError):
            return "ERROR"
        if count <= 0 or skipped or expected or unexpected:
            return "EMPTY_OR_SKIPPED"
        if errors:
            return "ERROR"
        return "FAIL" if failures else "PASS"


def grade(case, code, tests):
    fixed = case.source.replace(case.bug, case.fix)
    checks = {
        "public": check(case, code, suite(case.public)),
        "hidden": check(case, code, suite(case.hidden)),
        "candidate": check(case, code, tests),
        "reference": check(case, fixed, tests),
        "original": check(case, case.source, tests),
    }
    variants = [
        check(case, case.source.replace(case.bug, mutant), tests)
        for mutant in case.mutants
    ]
    killed = variants.count("FAIL")
    ok = all(
        checks[k] == "PASS" for k in ("public", "hidden", "candidate", "reference")
    )
    return {
        "checks": checks,
        "mutations": variants,
        "killed": killed,
        "total": len(variants),
        "quality_pass": ok and checks["original"] == "FAIL" and killed == len(variants),
    }


def fingerprint(root):
    result = {}
    for path in root.rglob("*"):
        rel = path.relative_to(root)
        if rel.parts[0] in (".git", ".slopgate") or "__pycache__" in rel.parts:
            continue
        if path.is_symlink():
            raise ValueError("unexpected link")
        if path.is_file():
            result[rel.as_posix()] = hashlib.sha256(path.read_bytes()).hexdigest()
    return result


def assess(root, case, before):
    after = fingerprint(root)
    changed = sorted(
        k for k in set(before) | set(after) if before.get(k) != after.get(k)
    )
    module = case.module + ".py"
    if changed != sorted([module, TEST]) or not all(k in after for k in [module, TEST]):
        return {"quality_pass": False, "changed": changed, "scope_pass": False}
    return dict(
        grade(
            case,
            (root / module).read_text(encoding="utf8"),
            (root / TEST).read_text(encoding="utf8"),
        ),
        changed=changed,
        scope_pass=True,
    )


def call(root, name, **args):
    req = {
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": name,
            "arguments": args,
            "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"},
        },
    }
    reply = sp.run(
        [BINARY, "--root", root, "serve"],
        input=(json.dumps(req) + "\n").encode(),
        cwd=root,
        capture_output=True,
        check=True,
        timeout=30,
    )
    result = json.loads(reply.stdout)["result"]
    if result["isError"]:
        raise RuntimeError(str(result["structuredContent"])[:300])
    return result["structuredContent"]


def calibrate(root, case):
    # References are used only in this offline control. This is never a model score.
    module = case.module + ".py"
    before = fingerprint(root)
    if check(case, case.source, suite(case.public)) != "PASS":
        raise RuntimeError("invalid starter public suite")
    if check(case, case.source, suite(case.hidden)) != "FAIL":
        raise RuntimeError("hidden checks did not expose the bug")
    call(
        root,
        "begin_task",
        title="control",
        requirements=[case.ticket],
        acceptance=["tests pass"],
        scope=[module, TEST],
    )

    def patch(path, old, new):
        read = call(root, "inspect", path=path)
        call(
            root,
            "patch_exact",
            path=path,
            search=old,
            replace=new,
            expected_hash=read["expected_hash"],
        )

    patch(TEST, EMPTY, suite(case.regression))
    red = call(root, "run_smart", argv=COMMAND.split(), verify=True)
    if (
        red["status"] != "FAIL"
        or red["exit"] != 1
        or "AssertionError" not in red.get("stderr_preview", "")
    ):
        raise RuntimeError("regression did not fail with an assertion")
    patch(module, case.bug, case.fix)
    green = call(root, "run_smart", argv=COMMAND.split(), verify=True)
    if green["status"] != "PASS" or green["test_passed"] != 2:
        raise RuntimeError(str(green)[:800])
    call(root, "finish_task")
    result = assess(root, case, before)
    if not result["quality_pass"]:
        raise RuntimeError(str(result))
    for mutant in case.mutants:
        if (
            check(case, case.source.replace(case.bug, mutant), suite(case.hidden))
            != "FAIL"
        ):
            raise RuntimeError("weak hidden checks or malformed mutant")
    controls = {}
    for kind, fake in {
        "literal": "self.assertTrue(True)",
        "empty": "pass",
        "skipped": "self.skipTest('later')",
        "always_failing": "self.assertEqual(1, 2)",
        "disconnected": "self.assertEqual(2 + 2, 4)",
    }.items():
        write(root, TEST, suite(fake))
        gate = call(root, "run_smart", argv=COMMAND.split(), verify=True)
        controls[kind] = gate["status"]
        if gate["status"] != "FAIL":
            raise RuntimeError(
                f"expected the gate to reject {kind}, received {gate['status']}"
            )
        if grade(case, case.source.replace(case.bug, case.fix), suite(fake))[
            "quality_pass"
        ]:
            raise RuntimeError("misleading regression was accepted")
    return dict(
        result,
        status="PASS",
        red=red["status"],
        green=green["status"],
        gate_on_bad_tests=controls,
        bad_suites_rejected_by_grader=len(controls),
    )


def score(root, case, before, run):
    if run["problem"]:
        return dict(run, status="UNVERIFIED")
    assessment = assess(root, case, before)
    completed = [name for name, state in run["tools"] if state == "completed"]
    accepted = None
    if run["arm"] in ("mcp", "previous", "grouped"):
        accepted = False
        required = {"sg_begin_task", "sg_patch_exact", "sg_run_smart", "sg_finish_task"}
        if run["arm"] == "grouped" or run.get("automatic"):
            required = {"sg_begin_task", "sg_patch_exact"}
        if (
            required.issubset(completed)
            and (root / ".slopgate/acceptance.json").is_file()
        ):
            # Revalidate receipt freshness in a new process after the last model edit.
            try:
                accepted = call(root.resolve(), "finish_task")["status"] == "PASS"
            except RuntimeError:
                pass
    passed = assessment["quality_pass"] and accepted is not False
    return dict(
        run, **assessment, mcp_accepted=accepted, status="PASS" if passed else "FAIL"
    )


def experiment(name, arm, args):
    case = FRESH[name] if args.fresh else CASES[name]
    with tempfile.TemporaryDirectory(prefix="sg-experiment-") as tmp:
        root = Path(tmp) / "project"
        root.mkdir()
        prepare(root, case)
        if arm == "control":
            return dict(case=name, arm=arm, **calibrate(root, case))
        before = fingerprint(root)
        run = invoke(
            root,
            case,
            arm,
            args.model,
            args.timeout,
            Path(tmp) / "config",
            args.repair_profile,
            args.automatic,
        )
        run["automatic"] = args.automatic
        result = dict(case=name, **score(root, case, before, run))
        if args.include_diff:
            lines = []
            for filename, old in ((case.module + ".py", case.source), (TEST, EMPTY)):
                path = root / filename
                if (
                    path.is_file()
                    and not path.is_symlink()
                    and path.stat().st_size <= 100_000
                ):
                    new = path.read_text(encoding="utf8")
                    lines.extend(
                        difflib.unified_diff(
                            old.splitlines(True),
                            new.splitlines(True),
                            "a/" + filename,
                            "b/" + filename,
                        )
                    )
            result["diff"] = "".join(lines)
        return result


def main():
    global BINARY
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=BINARY)
    parser.add_argument(
        "--previous", type=Path, help="Include a frozen previous binary as an extra arm"
    )
    parser.add_argument("--seed", type=int, default=8675309)
    parser.add_argument(
        "--live",
        action="store_true",
        help="send synthetic tickets to a free OpenCode model",
    )
    parser.add_argument("--model", default=MODEL)
    parser.add_argument(
        "--case",
        choices=tuple(CASES) + tuple(FRESH),
        action="append",
        help="repeat to select several tickets",
    )
    parser.add_argument(
        "--arm", choices=("mcp", "plain", "both", "grouped", "workflow"), default="both"
    )
    parser.add_argument(
        "--include-diff",
        action="store_true",
        help="include small candidate diffs in the local report",
    )
    parser.add_argument("--repeat", type=int, default=1)
    parser.add_argument("--timeout", type=int, default=300)
    parser.add_argument("--out", type=Path, help="write incremental JSON results")
    parser.add_argument("--repair-profile", action="store_true")
    parser.add_argument(
        "--automatic",
        action="store_true",
        help="Compare untuned OpenCode defaults and plain on identical prompts",
    )
    parser.add_argument(
        "--fresh",
        action="store_true",
        help="Use the independent untuned-client ticket set",
    )
    args = parser.parse_args()
    tickets = FRESH if args.fresh else CASES
    if args.fresh and not args.automatic:
        parser.error("--fresh requires --automatic")
    if any(k not in tickets for k in args.case or []):
        parser.error("select cases from the active ticket set")
    if args.automatic:
        if args.arm != "both" or args.repair_profile:
            parser.error("--automatic requires --arm both without --repair-profile")
        os.environ.pop("SG_WORKFLOW_EXPERIMENT", None)
    if args.repair_profile and args.arm not in ("workflow", "grouped"):
        parser.error("--repair-profile requires --arm workflow or grouped")
    if args.arm in ("workflow", "grouped"):
        os.environ["SG_WORKFLOW_EXPERIMENT"] = "1"
    candidate = args.binary.resolve()
    BINARY = candidate
    rng = random.Random(args.seed)
    if args.previous and not args.previous.is_file():
        parser.error("missing previous binary")
    if not BINARY.is_file():
        parser.error("build SlopGate with cargo build --release --locked")
    if args.repeat < 1 or args.timeout < 1:
        parser.error("repeat and timeout must be positive")
    if args.live and not (
        args.model.startswith("opencode/") and args.model.endswith("-free")
    ):
        parser.error("select an opencode/*-free model")
    if args.include_diff and not (args.live and args.out):
        parser.error("--include-diff requires --live and --out")
    if args.out and args.out.exists():
        parser.error("choose a new report path to preserve previous measurements")
    report = {
        "binary_sha256": hashlib.sha256(BINARY.read_bytes()).hexdigest(),
        "python": sys.version.split()[0],
        "results": [],
        "seed": args.seed,
        "automatic": args.automatic,
        "repair_profile": args.repair_profile,
        "workflow_prompt": args.arm in ("workflow", "grouped"),
        "fresh": args.fresh,
        "planned_cases": args.case or list(tickets),
        "repeat": args.repeat,
        "grader_sha256": hashlib.sha256(
            Path(__file__).read_bytes()
            + Path(__file__).with_name("cases.py").read_bytes()
            + Path(__file__).with_name("fresh.py").read_bytes()
        ).hexdigest(),
        "previous_sha256": hashlib.sha256(args.previous.read_bytes()).hexdigest()
        if args.previous
        else None,
    }
    if args.live:
        report["opencode_version"] = sp.check_output(
            [opencode_exe(), "--version"], text=True, timeout=15
        ).strip()
    for trial in range(args.repeat):
        for idx, name in enumerate(args.case or tickets):
            arms = ["control"]
            if args.live:
                arms = ["mcp", "plain"] if args.arm == "both" else [args.arm]
                if args.arm == "workflow":
                    arms = ["grouped", "plain"]
                if args.previous:
                    arms.append("previous")
                rng.shuffle(arms)
            report["planned_arms"] = sorted(arms)
            for arm in arms:
                BINARY = args.previous.resolve() if arm == "previous" else candidate
                frozen = report[
                    "previous_sha256" if arm == "previous" else "binary_sha256"
                ]
                if hashlib.sha256(BINARY.read_bytes()).hexdigest() != frozen:
                    raise RuntimeError("frozen binary changed during trial")
                try:
                    row = experiment(name, arm, args)
                except (OSError, RuntimeError, ValueError, sp.SubprocessError) as exc:
                    row = {
                        "case": name,
                        "arm": arm,
                        "status": "UNVERIFIED",
                        "problem": str(exc)[:400],
                    }
                row["trial"] = trial + 1
                row["binary_sha256"] = None if arm == "plain" else frozen
                report["results"].append(row)
                detail = row.get("problem") or (
                    f"mutants {row.get('killed', 0)}/{row.get('total', len(tickets[name].mutants))}"
                    f"  steps {row.get('model_steps', '-')}  seconds {row.get('elapsed_s', '-')}"
                )
                print(f"{name}  {arm}  {row['status']}  {detail}", flush=True)
                if args.out:
                    args.out.parent.mkdir(parents=True, exist_ok=True)
                    args.out.write_text(
                        json.dumps(report, indent=2) + "\n", encoding="utf8"
                    )
                if row.get("problem") == "provider_free_limit":
                    return 2
    statuses = {r["status"] for r in report["results"]}
    return 1 if "FAIL" in statuses else 2 if "UNVERIFIED" in statuses else 0


if __name__ == "__main__":
    sys.exit(main())
