"""Replay one scoped repair on every first public failure in a saved MCP arm."""
import argparse
import json
import subprocess
import tempfile
import time
from pathlib import Path

from scoped_edit import accept, outcomes, parse_edit
from trial import (BIN, D, Judge, calibrate, check, digest, emit, load, now,
                   save, serve, session, strip, write)


def selected(folder):
    tasks = {t["ex"]: t for t in load(folder/"manifest.json")["tasks"]}
    rows = [r for r in map(json.loads, (folder/"attempts.jsonl").read_bytes().splitlines())
            if r["arm"] == "mcp"]
    check(len(rows) == len(tasks) and {r["ex"] for r in rows} == tasks.keys(), "incomplete arm")
    for row in rows:
        events = row["events"]
        if next(e["public_pass"] for e in events if "public_pass" in e):
            continue
        answers = [e["response"] for e in events if "response" in e]
        first = strip(answers[0]["choices"][0]["message"]["content"])
        yield tasks[row["ex"]], first, answers[1]["usage"]["total_tokens"]


def attempt(judge, client, t, source, cached=None):
    start = time.monotonic()
    stem = t["ex"].replace("-", "_")
    target, caller = stem+".py", stem+"_test.py"
    public = t["public"].encode()
    count = t["counts"][0]
    base = judge.test(t["ex"], source, public, details=True)
    before = outcomes(base, count)
    check(before and not base["green"], base["tail"])
    sample = "\n".join(s for s in base["log"].splitlines() if not s.endswith(" ... ok"))
    sample = sample.encode()[:16384].decode(errors="ignore")
    data = dict(ex=t["ex"], source=source, before=before, sample=sample, kept=False)
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        write(root, {target: source, caller: t["public"]})
        with session(BIN, root) as (call, send, _):
            call("begin_task", title="Repair a failing public call", scope=[target, caller])
            info = call("probe", kind="repair", target=target, caller=caller, sample=sample)
            data["report"] = info
            if client is None and cached is None:
                return data
            evidence = {k: info[k] for k in ("cases", "candidates", "diagnosis")}
            messages = [
                dict(role="system", content=(
                    "Repair one Python function. Return only an unindented complete def with its exact "
                    "original signature. No decorators or explanation. Keep the interface and all passing "
                    "behavior. Use the specification to generalize. Caller matches are hypotheses.")),
                dict(role="user", content="Specification\n"+t["docs"]+"\nImplementation\n"+source+
                     "\nFailure evidence\n"+json.dumps(evidence, separators=(",", ":"))+
                     "\nChoose the function that addresses the root cause. First line must be "
                     "# Class.method or # function with its exact qualified name, then the def.")]
            if cached is None:
                reply = client.ask(messages, [], 1800, 380)
                data.update(request=messages, response=reply, tokens=reply["usage"]["total_tokens"])
            else:
                check(cached["before"] == before and cached["request"][1]["content"].startswith(
                    "Specification\n"+t["docs"]+"\nImplementation\n"+source+"\nFailure evidence\n"),
                    "saved public inputs changed")
                reply = cached["response"]
                data.update(replayed=True, response=reply, tokens=0)
            edit = parse_edit(reply["choices"][0])
            if edit is None:
                data["rejection"] = "incomplete or missing qualified name"
            else:
                args = dict(path=target, expected_hash=info["expected_hash"],
                            symbol=edit[0], replace=edit[1])
                patch = send("tools/call", dict(name="patch_exact", arguments=args))
                data["patch"] = patch
                if patch.get("isError"):
                    data["rejection"] = "guard"
                else:
                    candidate = (root/target).read_text(encoding="utf8")
                    result = judge.test(t["ex"], candidate, public, details=True)
                    after = outcomes(result, count)
                    data.update(after=after, public_tail=result["tail"], candidate=candidate)
                    if accept(before, after):
                        data.update(kept=True, source=candidate)
                    else:
                        data["rejection"] = "no strict improvement or incomplete evidence"
    data["seconds"] = time.monotonic()-start
    return data


def grade(out, folder, judge):
    submissions = out/"attempts.jsonl"
    frozen = digest(submissions)
    rows = list(map(json.loads, submissions.read_bytes().splitlines()))
    tasks = [t for t, _, _ in selected(folder)]
    check([r["ex"] for r in rows] == [t["ex"] for t in tasks], "incomplete submissions")
    grades = []
    for t, r in zip(tasks, rows):
        results = {}
        for part, count in zip(("public", "held", "full"), t["counts"]):
            result = judge.test(t["ex"], r["source"], t[part].encode())
            results[part] = result
            results[part+"_pass"] = result["green"] and result["count"] == count
        grades.append(dict(ex=t["ex"], **results))
    check(frozen == digest(submissions), "changed submissions")
    save(out/"end.json", dict(submissions=frozen, end=now(), grades=grades))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("out", type=Path)
    p.add_argument("--from-run", type=Path, default=D/"transfer2")
    mode = p.add_mutually_exclusive_group()
    mode.add_argument("--live", action="store_true")
    mode.add_argument("--bundle", action="store_true",
                      help="Live coordinated repair of the same failures, with a shared 1800 completion-token cap")
    mode.add_argument("--behavior", action="store_true",
                      help="As --bundle with supplemental public sequence checks. Grades use the original suites.")
    mode.add_argument("--replay", type=Path, help="Recheck frozen replies without model calls")
    p.add_argument("--server", type=Path, default=Path("D:/Tools/llama-b13418/llama-server.exe"))
    p.add_argument("--model", type=Path, default=Path.home()/
                   "Documents/Codex/Models/Qwen4-UB-Q4_K_XL/Qwen4-35B-A3B-UB-Q4_K_XL.gguf")
    p.add_argument("--layers", type=int, default=12)
    args = p.parse_args()
    out, folder = args.out.resolve(), args.from_run.resolve()
    judge = Judge()
    tasks = list(selected(folder))
    if args.replay:
        saved = args.replay/"attempts.jsonl"
        check(digest(saved) == load(args.replay/"end.json")["submissions"], "replies changed")
        parent = load(args.replay/"manifest.json")
        check(digest(folder/"attempts.jsonl") == parent["parent"] and
              digest(folder/"manifest.json") == parent["tasks"], "source study changed")
        cached = list(map(json.loads, saved.read_bytes().splitlines()))
        check([r["ex"] for r in cached] == [t["ex"] for t, _, _ in tasks], "incomplete replies")
        out.mkdir(exist_ok=False)
        save(out/"manifest.json", dict(start=now(), binary=digest(BIN), replies=digest(saved),
             code={n: digest(Path(__file__).with_name(n)) for n in
                   ("targeted.py", "scoped_edit.py", "sandbox.py", "trial.py")}))
        for (t, src, _), record in zip(tasks, cached):
            row = attempt(judge, None, t, src, record)
            emit(out/"attempts.jsonl", row)
            print(t["ex"], row["kept"], row.get("rejection"), flush=True)
        return grade(out, folder, judge)
    if args.behavior:
        args.bundle = True
    if not (args.live or args.bundle):
        for t, src, _ in tasks:
            row = attempt(judge, None, t, src)
            print(t["ex"], len(row["before"]), [v["symbol"] for v in row["report"]["candidates"]])
        return
    original = load(folder/"manifest.json")
    check(digest(args.model).lower() == original["model"]["hash"].lower(), "model changed")
    check(digest(args.server) == original["server"], "server changed")
    out.mkdir(exist_ok=False)
    save(out/"manifest.json", dict(start=now(), binary=digest(BIN), model=original["model"],
         bundle=args.bundle, behavior=args.behavior, completion_cap=1800, seed=43, temperature=0, layers=args.layers, server=original["server"],
         parent=digest(folder/"attempts.jsonl"), tasks=digest(folder/"manifest.json"),
         selected=[t["ex"] for t, _, _ in tasks], code={n: digest(Path(__file__).with_name(n))
         for n in ("targeted.py", "trial.py", "sandbox.py", "scoped_edit.py", "transfer_bundle.py",
                   "coordinated_feedback.py", "transfer_checks.py")}))
    proc, client, cmd = serve(args, out)
    try:
        a, b = calibrate(client, proc)
        check(a["choices"][0]["message"]["content"].strip() == "READY", "calibration")
        f = b["choices"][0]["message"]["tool_calls"][0]["function"]
        check(f["name"] == "echo" and json.loads(f["arguments"]) == {"value": "apple"}, "function")
        save(out/"server.json", dict(cmd=cmd, calibration=[a, b]))
        for t, src, previous in tasks:
            if args.bundle:
                from transfer_bundle import coordinated_attempt
                if args.behavior:
                    from transfer_checks import with_checks
                    t = with_checks(t)
                row = coordinated_attempt(judge, client, t, src, BIN)
            else:
                row = attempt(judge, client, t, src)
            emit(out/"attempts.jsonl", dict(previous_retry_tokens=previous, **row))
            print(t["ex"], row["kept"], row.get("rejection"), row["tokens"], flush=True)
    finally:
        proc.terminate()
        try:
            proc.wait(10)
        except subprocess.TimeoutExpired:
            proc.kill()
    grade(out, folder, judge)


if __name__ == "__main__":
    main()
