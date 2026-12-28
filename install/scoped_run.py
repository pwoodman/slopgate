"""Run a staged OpenCode 2 task. Only an explicit --retry-unused allows a second model session."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("sg_opencode", HERE / "opencode.py")
oc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(oc)


def current(root, task, report):
    """A missing pin, renamed path or changed source invalidates a status."""
    paths = [task["caller"], task["contract"], *task.get("graphFiles", [])]
    if task.get("behaviorModule"):
        paths.append(task["behaviorModule"] + ".py")
    items = report.get("inputs", [])
    if not isinstance(items, list) or any(not isinstance(i, list) or len(i) != 2 for i in items):
        return False
    if [item[0] for item in items] != paths:
        return False
    for name, expected in [[task["target"], report.get("version")], *items]:
        file = root / name
        if Path(name).is_absolute() or ".." in Path(name).parts:
            return False
        try:
            if not file.is_file() or file.resolve() != file or not file.is_relative_to(root):
                return False
            if hashlib.sha256(file.read_bytes()).hexdigest() != expected:
                return False
        except OSError:
            return False
    return True


def classify(root, task, report, events, code):
    errors = [e.get("error", {}).get("type", "client") for e in events if e.get("type") == "error"]
    if errors or code:
        reason = errors[0] if errors else "client"
        if reason.startswith("provider."):
            return "provider_error"
        if reason.startswith("compaction.") or reason == "output-limit":
            return reason
        return "client_error"
    if not report or not current(root, task, report):
        return "unverified"
    status = report.get("status")
    if status == "pending" and not report.get("attempts"):
        return "unused_proposal"
    if status == "verified" and not report.get("attempts"):
        return "unverified"
    return status if status in ("verified", "saved_unverified", "no_action", "unsolved",
                                "invalid_edit", "verification_failed", "approval_required") else "unverified"


def run(root, env, cli, model, prompt, task, retry, *, timeout=None):
    summary = []
    for attempt in range(2 if retry else 1):
        if attempt and not current(root, task, report):
            outcome = "unverified"
            break
        with tempfile.TemporaryDirectory(prefix="sg-decision-") as directory:
            result = subprocess.run(
                [str(cli), "run", "--standalone", "--agent", "build", "--format", "json",
                 "--archived", "--title", "Scoped repair", "--model", model, "--", prompt], cwd=root,
                env=dict(env, SLOPGATE_SCOPED_REPORT=directory), stdout=subprocess.PIPE, timeout=timeout)
            try:
                events = [json.loads(s) for s in result.stdout.splitlines() if s.startswith(b"{")]
                reports = sorted(Path(directory).glob("*.json"))
                report = json.loads(reports[-1].read_bytes()) if reports else {}
                outcome = classify(root, task, report, events, result.returncode)
            except (ValueError, TypeError, AttributeError, OSError):
                report, events, outcome = {}, [], "client_error"
            tokens = [e["part"]["tokens"] for e in events
                      if e.get("type") == "step_finish" and "tokens" in e.get("part", {})]
            summary.append(dict(outcome=outcome, calls=report.get("attempts", 0),
                                version=report.get("version"), proposal=report.get("proposal"),
                                usage=tokens))
            if outcome != "unused_proposal" or attempt or not retry:
                break
            # Fresh context. Never execute model prose, reuse an old ID, or auto-approve.
            prompt += ("\nNo edit was made. Review the current proposal. Use one actual tool call "
                       "to accept it or decline it. Do not return a code block or claim a save.")
    return dict(status=outcome, attempts=summary)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", type=Path)
    parser.add_argument("task", type=Path)
    parser.add_argument("--model", required=True)
    parser.add_argument("--prompt", required=True)
    parser.add_argument("--retry-unused", action="store_true")
    parser.add_argument("--no-auto-compaction", action="store_true",
                        help="Disable OpenCode automatic compaction for this invocation only.")
    parser.add_argument("--policy", type=Path, required=True)
    args = parser.parse_args()
    root = args.project.resolve(strict=True)
    task = json.loads(args.task.read_text(encoding="utf-8-sig"))
    policy = args.policy.resolve(strict=True)
    cli = oc.executable()
    if not root.is_dir() or cli.resolve().is_relative_to(root) or not oc.is_v2(cli):
        parser.error("Choose a trusted project and an external OpenCode 2 installation.")
    if cli.suffix.lower() in (".cmd", ".bat"):
        parser.error("Use a native OpenCode executable for noninteractive prompts.")
    if policy.is_relative_to(root) or task.get("stage") is not True:
        parser.error("Use an external trusted policy and a staged task.")
    exe = "slopgate.exe" if os.name == "nt" else "slopgate"
    binary = HERE / exe
    if not binary.is_file():
        binary = (HERE.parent / "target/release" / exe).resolve(strict=True)
    cfg = json.loads(os.environ.get("OPENCODE_CONFIG_CONTENT", "{}"))
    if args.no_auto_compaction:
        cfg.setdefault("compaction", {})["auto"] = False
    oc.register(cfg, binary, root, "general", v2=True)
    cfg["mcp"]["servers"]["slopgate"]["environment"]["SLOPGATE_POLICY"] = str(policy)
    env = dict(os.environ, OPENCODE_CONFIG_CONTENT=json.dumps(cfg),
               SLOPGATE_SCOPED_TASK=json.dumps(task))
    result = run(root, env, cli, args.model, args.prompt, task, args.retry_unused)
    print(json.dumps(result))
    return 0 if result["status"] == "verified" else 2


if __name__ == "__main__":
    sys.exit(main())
