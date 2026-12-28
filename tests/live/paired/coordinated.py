"""Run matched coordinated repairs on fresh, independent public/held-out exercises."""
import argparse
import ast
import json
import subprocess
import tempfile
import time
from hashlib import sha256
from pathlib import Path
from textwrap import dedent

from coordinated_cases import EXERCISES, FRESH, REGRESSION
from coordinated_feedback import MAX_EVIDENCE_BYTES, PROMPT_RATIO, failures, focus, initial, retry
from scoped_edit import evaluate, outcomes, parse_bundle
from trial import BIN, Judge, calibrate, check, digest, emit, load, now, save, serve, session, write

ARMS = ("plain", "mcp", "mcp_contracts")
GROUPS = {"fresh": FRESH, "regression": REGRESSION, "all": EXERCISES}
PARTS = ("public", "held", "full")
MAX_TOKENS = 640
TEMPERATURE = 0.2
CODE = ("coordinated.py", "coordinated_cases.py", "coordinated_feedback.py", "scoped_edit.py", "sandbox.py",
        "trace_state.py", "trial.py")


def run_tests(judge, case, source, part):
    tests = getattr(case, part)
    count = sum(isinstance(n, ast.FunctionDef) and n.name.startswith("test_")
                for n in ast.walk(ast.parse(tests)))
    result = judge.test(case.name, source, tests.encode(), details=True)
    return outcomes(result, count), result


def preflight(judge, exercises):
    baselines = {}
    for case in exercises:
        parts = {}
        for part in PARTS:
            expected, result = run_tests(judge, case, case.reference, part)
            check(expected and result["green"], (case.name, part, result["tail"]))
            parts[part] = expected
        check(not parts["public"].keys() & parts["held"].keys() and
              parts["public"] | parts["held"] == parts["full"], (case.name, "partition"))
        before, result = run_tests(judge, case, case.source, "public")
        check(before.keys() == parts["public"].keys() and
              "ok" in before.values() and not result["green"], (case.name, result["tail"]))
        problems = failures(result["log"])
        check(problems.keys() == {k for k, v in before.items() if v != "ok"} and
              any(".Public." in k for k in problems) and any(".Contracts." in k for k in before),
              (case.name, "missing public failure or contract"))
        baselines[case.name] = (parts, before, result)
    return baselines


def feedback(judge, case, name, status, problem):
    traced = judge.test(case.name, case.source, case.public.encode(), details=True, trace_cases=(name,))
    # Selective execution must reproduce both the status and the failure itself.
    if outcomes(traced, 1) != {name: status} or failures(traced["log"]) != {name: problem}:
        return {}
    return traced["trace"]


def repair(judge, binary, case, baseline, arm, seed, client):
    start = time.monotonic()
    _, before, result = baseline
    problems = failures(result["log"])
    path, caller = case.name + ".py", case.name + "_test.py"
    turns = []
    with tempfile.TemporaryDirectory() as temp, session(binary, Path(temp), timeout=90) as (call, send, _):
        root = Path(temp)
        write(root, {path: case.source, caller: case.public})
        task = call("begin_task", title="Repair public behavior", scope=[path, caller], read=[path])
        expected_hash = task["inspection"]["expected_hash"] if task.get("inspection") else digest(root/path)
        evidence = {}
        probe = {}
        if arm != "plain":
            name = focus({k: v for k, v in problems.items() if ".Public." in k})
            args = dict(kind="repair", target=path, caller=caller, sample=problems[name],
                        detail="minimal" if arm == "mcp" else "focused")
            report = call("probe", **args)
            probe = dict(arguments=args, result=report,
                         bytes=len(json.dumps(report, ensure_ascii=False, separators=(",", ":")).encode()))
            check(expected_hash == report["expected_hash"], "source hash differs")
            evidence = {k: report[k] for k in ("cases", "candidates", "dependencies", "contracts")}
            if report.get("behavior"):
                evidence["behavior"] = report["behavior"]
            evidence["focus"] = name
            evidence["public_state_trace"] = feedback(judge, case, name, before[name], problems[name])

        def attempt(messages, source, previous, snapshot, reason="initial"):
            reply = client.ask(messages, [], MAX_TOKENS, 380, seed=seed, temperature=TEMPERATURE)
            edits = parse_bundle(reply["choices"][0])
            decision = evaluate(judge, case.name, source, case.public.encode(), previous, len(previous),
                                root, send, path, snapshot, edits)
            turns.append(dict(request=messages, response=reply, before=previous, reason=reason, **decision))
            return decision

        messages = initial(case, before, problems, evidence, arm == "mcp_contracts", client)
        selected = attempt(messages, case.source, before, expected_hash)
        if selected.get("rejection") == "invalid or incomplete edit bundle":
            # No write occurred. Never choose between duplicate implementations.
            previous = turns[0]["response"]["choices"][0]["message"]["content"] or ""
            correction = ("Your last bundle was invalid or incomplete. No edits were applied. "
                          "Resubmit your final solution once. Include each changed symbol exactly once. "
                          "Start each complete definition with # edit: qualified_name on its own line. "
                          "No commentary, alternative versions, or fences.")
            messages = messages + [dict(role="assistant", content=previous), dict(role="user", content=correction)]
            selected = attempt(messages, case.source, before, expected_hash, "invalid_bundle")
        elif selected["kept"] and any(v != "ok" for v in selected["after"].values()):
            source = selected["source"]
            observed, replay = run_tests(judge, case, source, "public")
            remaining = failures(selected["public_log"])
            reproducible = (observed == selected["after"] and
                            remaining.keys() == {k for k, v in observed.items() if v != "ok"} and
                            remaining == failures(replay["log"]))
            turns[0]["reproduced"] = reproducible
            if reproducible:
                snapshot = sha256(source.encode()).hexdigest()
                second = attempt(retry(case, source, remaining), source, observed, snapshot, "remaining_failure")
                if second["kept"]:
                    selected = second
    return dict(ex=case.name, seed=seed, arm=arm, before=before, evidence=evidence, probe=probe,
                turns=turns, seconds=time.monotonic()-start, kept=selected["kept"],
                source=selected["source"], after=selected.get("after"), rejection=selected.get("rejection"))


def costs(row):
    usage = [turn["response"]["usage"] for turn in row["turns"]]
    return dict(initial_prompt_tokens=usage[0]["prompt_tokens"],
                prompt_tokens=sum(u["prompt_tokens"] for u in usage),
                completion_tokens=sum(u["completion_tokens"] for u in usage),
                total_tokens=sum(u["total_tokens"] for u in usage),
                seconds=row["seconds"], retries=len(usage) - 1)


def summary(pairs, grades):
    """Count paired full-suite outcomes and include the cost of rejected retries."""
    result = {}
    for arm in ARMS:
        rows = [r for r in grades if r["arm"] == arm]
        result[arm] = dict(
            passes={p: sum(r[p]["passed"] for r in rows) for p in PARTS},
            **{k: sum(r["cost"][k] for r in rows) for k in rows[0]["cost"]})
        for key in ("initial_prompt_tokens", "prompt_tokens"):
            ratio = result[arm][key] / result["plain"][key]
            result[arm][key + "_vs_plain"] = ratio
            result[arm][key + "_within_target"] = ratio <= PROMPT_RATIO
        for other in ARMS[:ARMS.index(arm)]:
            wins = sum(p[arm] and not p[other] for p in pairs)
            losses = sum(p[other] and not p[arm] for p in pairs)
            result[arm]["full_vs_" + other] = dict(wins=wins, losses=losses,
                                                  ties=len(pairs) - wins - losses)
    return result


def grade(out, judge, seeds, baselines):
    path = out / "attempts.jsonl"
    frozen = digest(path)
    rows = [json.loads(line) for line in path.read_bytes().splitlines()]
    cases = {case.name: case for case in EXERCISES if case.name in baselines}
    expected = {(case, seed, arm) for case in cases for seed in seeds for arm in ARMS}
    check(len(rows) == len(expected) and
          {(r["ex"], r["seed"], r["arm"]) for r in rows} == expected, "incomplete pairs")
    paired = {}
    grades = []
    for row in rows:
        case = cases[row["ex"]]
        parts, _, _ = baselines[case.name]
        result = {}
        for part in PARTS:
            observed, run = run_tests(judge, case, row["source"], part)
            result[part] = dict(passed=run["green"] and observed == parts[part], outcomes=observed)
        paired.setdefault((case.name, row["seed"]), {})[row["arm"]] = result["full"]["passed"]
        grades.append(dict(ex=case.name, seed=row["seed"], arm=row["arm"], kept=row["kept"], cost=costs(row),
                           source_sha256=sha256(row["source"].encode()).hexdigest(), **result))
    check(frozen == digest(path), "submissions changed during grading")
    pairs = [dict(ex=name, seed=seed, **arms) for (name, seed), arms in paired.items()]
    totals = {arm: sum(r[arm] for r in pairs) for arm in ARMS}
    by_exercise = {name: summary([p for p in pairs if p["ex"] == name],
                                 [g for g in grades if g["ex"] == name]) for name in cases}
    save(out/"end.json", dict(submissions=frozen, pairs=pairs, full_passes=totals,
                              grades=grades, by_exercise=by_exercise,
                              overall=summary(pairs, grades), end=now()))
    print("Full suite passes", totals, "across", len(pairs), "matched groups", flush=True)


def controls(judge, binary, baselines):
    class Fixed:
        def __init__(self, *replies):
            self.replies = iter(replies)

        def request(self, endpoint, payload):
            check(endpoint == "/tokenize", endpoint)
            return {"tokens": payload["content"].encode()}

        def ask(self, *_args, **_kwargs):
            return {"choices": [{"finish_reason": "stop", "message": {"content": next(self.replies)}}]}

    def definitions(source):
        parsed = ast.parse(source)
        return {prefix + node.name: ast.get_source_segment(source, node)
                for block in parsed.body
                for prefix, node in ([(block.name + ".", method) for method in block.body]
                                     if isinstance(block, ast.ClassDef) else [("", block)])
                if isinstance(node, ast.FunctionDef)}

    for case in EXERCISES:
        if case.name not in baselines:
            continue
        before = definitions(case.source)
        edits = []
        for name, source in definitions(case.reference).items():
            if source != before[name]:
                first, _, rest = source.partition("\n")
                body = first + "\n" + "\n".join("    " + line for line in dedent(rest).splitlines())
                edits.append(f"# edit: {name}\n{body}")
        check(len(edits) > 1, case.name)
        row = repair(judge, binary, case, baselines[case.name], "mcp", 43, Fixed("\n".join(edits)))
        check(row["kept"] and row["source"] == case.reference and row["evidence"]["public_state_trace"], row)
        duplicate = "\n".join(edits + edits[:1])
        rejected = repair(judge, binary, case, baselines[case.name], "plain", 43, Fixed(duplicate, duplicate))
        check(not rejected["kept"] and len(rejected["turns"]) == 2 and rejected["source"] == case.source, rejected)
        rescued = repair(judge, binary, case, baselines[case.name], "mcp", 43, Fixed(duplicate, "\n".join(edits)))
        check(rescued["source"] == case.reference and rescued["turns"][1]["reason"] == "invalid_bundle"
              and "patch" not in rescued["turns"][0], rescued)
        if case.name == "parcel_board":
            normalized = "\n".join(edits).replace("self.parcels[key] = label.strip()", "self.parcels[key] = key")
            wrong = repair(judge, binary, case, baselines[case.name], "plain", 43, Fixed(normalized))
            check(not wrong["kept"] and wrong["after"]["parcel_board_test.Public.test_display_spelling"] == "FAIL",
                  wrong)
            # Leave just the missing-ID argument wrong, then repair it or regress.
            partial = "\n".join(edits).replace("raise KeyError(label.strip())", "raise KeyError(key)")
            correct = next(edit for edit in edits if edit.startswith("# edit: Board.remove\n"))
            regress = "# edit: Board.remove\ndef remove(self, label):\n    return None"
            for arm in ARMS:
                fixed = repair(judge, binary, case, baselines[case.name], arm, 43, Fixed(partial, correct))
                check(len(fixed["turns"]) == 2 and fixed["source"] == case.reference, fixed)
                prompt = fixed["turns"][1]["request"][1]["content"]
                check("expected ('Missing-17',), actual ('missing-17',)" in prompt, prompt)
            safe = repair(judge, binary, case, baselines[case.name], "plain", 43, Fixed(partial, regress))
            check(len(safe["turns"]) == 2 and not safe["turns"][1]["kept"] and
                  safe["source"] == safe["turns"][0]["source"], safe)
        print("Control", case.name, "coordinated edits retained and duplicate bundle rejected", flush=True)
    case = REGRESSION[0]
    if case.name not in baselines:
        return
    regress = Fixed("# edit: Board._key\ndef _key(self, label):\n    return label.strip().casefold()\n"
                    "# edit: Board.remove\ndef remove(self, label):\n    return None")
    row = repair(judge, binary, case, baselines[case.name], "plain", 43, regress)
    check(not row["kept"] and row["source"] == case.source and row["after"] and
          any(row["after"][k] != "ok" for k, v in row["before"].items() if v == "ok") and
          any(row["after"][k] == "ok" for k, v in row["before"].items() if v != "ok"), row)


def schedule(exercises, seeds):
    for repeat, seed in enumerate(seeds):
        for index, case in enumerate(exercises):
            offset = (index + repeat) % len(ARMS)
            for arm in ARMS[offset:] + ARMS[:offset]:
                yield case, seed, arm


def resume_prefix(out, jobs):
    files = sorted((out/"completed").glob("*.json"))
    check(len(files) <= len(jobs), "unexpected checkpoints")
    rows = []
    for i, path in enumerate(files):
        case, seed, arm = jobs[i]
        check(path.name == f"{i:06d}-{digest(path)}.json", "checkpoint missing or changed")
        row = load(path)
        check((row["ex"], row["seed"], row["arm"]) == (case.name, seed, arm), "trial order changed")
        rows.append(row)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--live", action="store_true")
    modes.add_argument("--resume", action="store_true", help="Continue an interrupted live run in place")
    modes.add_argument("--grade-only", action="store_true")
    modes.add_argument("--show-trace", nargs=3, metavar=("EXERCISE", "SEED", "ARM"),
                       help="Read recorded MCP evidence without starting the model or WASI.")
    parser.add_argument("--binary", type=Path, default=BIN)
    parser.add_argument("--server", type=Path, default=Path("D:/Tools/llama-b13418/llama-server.exe"))
    parser.add_argument("--model", type=Path, default=Path.home() /
                        "Documents/Codex/Models/Qwen4-UB-Q4_K_XL/Qwen4-35B-A3B-UB-Q4_K_XL.gguf")
    parser.add_argument("--layers", type=int, default=12)
    parser.add_argument("--seeds", type=int, nargs="+", default=[43, 89])
    parser.add_argument("--group", choices=GROUPS, help="Live runs default to fresh. Controls default to all.")
    args = parser.parse_args()
    if args.resume:
        args.live = True
    if len(set(args.seeds)) != len(args.seeds) or min(args.seeds) < 0:
        parser.error("seeds must be distinct nonnegative integers")
    out, binary = args.out.resolve(), args.binary.resolve()
    if args.show_trace:
        exercise, seed, arm = args.show_trace
        with (out/"attempts.jsonl").open(encoding="utf8") as stream:
            for row in map(json.loads, stream):
                if (row["ex"], str(row["seed"]), row["arm"]) == (exercise, seed, arm) and row["evidence"]:
                    print(json.dumps(row["evidence"], indent=2))
                    return
        parser.error("No recorded MCP evidence for that exercise, seed and arm")
    code = {name: digest(Path(__file__).with_name(name)) for name in CODE}
    code["automation.py"] = digest(Path(__file__).resolve().parents[2] / "automation.py")
    if args.grade_only:
        manifest = load(out/"manifest.json")
        check(manifest["code"] == code and manifest["arms"] == list(ARMS), "grader or inputs changed")
        group = manifest["group"]
        check(args.group in (None, group) and manifest["exercises"] == [c.name for c in GROUPS[group]],
              "exercise group changed")
    else:
        group = args.group or ("fresh" if args.live else "all")
    exercises = GROUPS[group]
    judge = Judge()
    baselines = preflight(judge, exercises)
    if args.grade_only:
        return grade(out, judge, manifest["seeds"], baselines)
    if not args.live:
        return controls(judge, binary, baselines)
    jobs = list(schedule(exercises, args.seeds))
    settings = dict(layers=args.layers, seeds=args.seeds, model=digest(args.model),
                                  server=digest(args.server), binary=digest(binary), code=code,
                                  group=group, exercises=[c.name for c in exercises], arms=ARMS,
                                  temperature=TEMPERATURE, max_tokens=MAX_TOKENS, max_retries=1,
                                  prompt_ratio_target=PROMPT_RATIO, max_evidence_bytes=MAX_EVIDENCE_BYTES)
    if args.resume:
        manifest = load(out/"manifest.json")
        check(not (out/"end.json").exists() and manifest == dict(settings, start=manifest["start"]),
              "completed run or changed configuration")
        check((out/"completed").is_dir(), "missing checkpoint directory")
    else:
        out.mkdir(exist_ok=False)
        (out/"completed").mkdir()
        save(out/"manifest.json", dict(settings, start=now()))
    rows = resume_prefix(out, jobs)
    if len(rows) < len(jobs):
        logs = out / ("resume-" + str(time.time_ns())) if args.resume else out
        logs.mkdir(exist_ok=True)
        collect(args, logs, out, jobs, len(rows), judge, binary, baselines)
        rows = resume_prefix(out, jobs)
    temp = out/"attempts.partial"
    temp.write_text("".join(json.dumps(row, ensure_ascii=False) + "\n" for row in rows), encoding="utf8")
    temp.replace(out/"attempts.jsonl")
    grade(out, judge, args.seeds, baselines)


def collect(args, logs, out, jobs, start, judge, binary, baselines):
    process, client, command = serve(args, logs)
    index = start
    try:
        calibration = calibrate(client, process)
        check(calibration[0]["choices"][0]["message"]["content"].strip() == "READY", "calibration")
        save(logs/"server.json", dict(command=command, calibration=calibration))
        for index, (case, seed, arm) in enumerate(jobs[start:], start):
            row = repair(judge, binary, case, baselines[case.name], arm, seed, client)
            temp = out/"completed"/"current.partial"
            temp.unlink(missing_ok=True)
            emit(temp, row)
            temp.rename(temp.with_name(f"{index:06d}-{digest(temp)}.json"))
            print(seed, case.name, arm, "retained" if row["kept"] else row.get("rejection"), flush=True)
    except (Exception, KeyboardInterrupt) as error:
        emit(out/"interruptions.jsonl", dict(index=index, reason=type(error).__name__))
        raise
    finally:
        if process.poll() is None:
            process.terminate()
        try:
            process.wait(10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


if __name__ == "__main__":
    main()
