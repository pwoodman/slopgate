"""Compare example-only and sequence-assisted repairs, then generate unseen sequences."""
import argparse
import json
import secrets
import subprocess
import time
from pathlib import Path

from scoped_edit import outcomes
from sequence_cases import SCENARIOS, operation_sequences
from transfer_bundle import coordinated_attempt
from trial import BIN, Judge, calibrate, check, digest, emit, load, now, save, serve


class FrozenFirst:
    """Only a changed second prompt is allowed to call the model in a follow-up."""
    def __init__(self, client, turns):
        self.client = client
        self.turns = turns
        self.calls = 0

    def ask(self, messages, *args, **kwargs):
        self.calls += 1
        if self.calls == 1:
            check(messages == self.turns[0]["request"], "first prompt changed")
            return self.turns[0]["response"]
        check(self.calls == 2 and messages != self.turns[1]["request"], "unchanged retry")
        return self.client.ask(messages, *args, **kwargs)


def test(judge, case, source, tests, count):
    result = judge.test(case.name, source, tests.encode(), details=True)
    observed = outcomes(result, count)
    check(observed, (case.name, result["tail"]))
    return dict(passed=result["green"], outcomes=observed, log=result["log"])


def suites(case, seed):
    reserved = case.reserved(seed)
    return {"examples": (case.public, 3),
            "development": (case.public + case.tests(case.examples, "Development"), 6),
            "reserved": (case.public.split("class Public(")[0] + case.tests(reserved, "Reserved"), len(reserved))}


def challenges(case):
    actions = tuple(dict.fromkeys(case.alphabet))
    groups = dict(reset=f"((a,) for a in {actions!r})",
                  pairs=f"((a, b) for a in {actions!r} for b in {actions!r})",
                  histories=repr(operation_sequences(actions, seed=43, count=4, length=4)))
    tests = case.public + case.tests(case.examples, "Development") + "\nclass Explore(unittest.TestCase):\n"
    for name, sequences in groups.items():
        tests += (f"    def test_{name}(self):\n"
                  f"        for history in {sequences}:\n"
                  "            check_sequence(self, make, initial, model(), apply, observe, history)\n")
    return tests, 6 + len(groups)


def explore(judge, case, client, binary, row):
    """Spend any unused second turn on a public transition failure after apparent success."""
    if not row["kept"] or set(row["after"].values()) != {"ok"}:
        return
    start = time.monotonic()
    public, count = challenges(case)
    result = test(judge, case, row["source"], public, count)
    check(all(result["outcomes"].get(k) == v for k, v in row["after"].items()), "unstable public suite")
    row["exploration"] = result
    remaining = 1800 - sum(t["response"]["usage"]["completion_tokens"] for t in row["turns"])
    if not result["passed"] and len(row["turns"]) == 1 and remaining > 0:
        task = dict(ex=case.name, docs=case.spec, public=public, counts=[count])
        retry = coordinated_attempt(judge, client, task, row["source"], binary,
                                    max_turns=1, budget=remaining)
        check(retry["before"] == result["outcomes"], "unstable challenge")
        retry["turns"][0]["reason"] = "sequence_failure"
        row["turns"].extend(retry["turns"])
        row["tokens"] += retry["tokens"]
        row["source"] = retry["source"]
        row["exploration_after"] = retry["after"]
    row["seconds"] += time.monotonic() - start


def controls(judge, seed):
    for case in SCENARIOS:
        for part, (tests, count) in dict(suites(case, seed), exploration=challenges(case)).items():
            expected = test(judge, case, case.reference, tests, count)
            starter = test(judge, case, case.source, tests, count)
            check(expected["passed"] and not starter["passed"], (case.name, part, expected["log"], starter["log"]))
        print("Control", case.name, "reference passed, starter failed all four suites", flush=True)


def grade(out, judge):
    path = out/"attempts.jsonl"
    frozen = digest(path)
    rows = list(map(json.loads, path.read_bytes().splitlines()))
    cases = {c.name: c for c in SCENARIOS}
    check(len(rows) == 2*len(cases) and {(r["ex"], r["arm"]) for r in rows} ==
          {(ex, arm) for ex in cases for arm in ("before", "after")}, "incomplete pairs")
    # Create the private sequence seed only after every submitted source is immutable.
    seed_file = out/"freeze.json"
    if not seed_file.exists():
        save(seed_file, dict(submissions=frozen, reserved_seed=secrets.randbits(64), utc=now()))
    freeze = load(seed_file)
    check(frozen == freeze["submissions"], "submissions changed")
    seed = freeze["reserved_seed"]
    controls(judge, seed)
    results = []
    for row in rows:
        case = cases[row["ex"]]
        grading = dict(suites(case, seed), exploration=challenges(case))
        parts = {part: test(judge, case, row["source"], tests, count)
                 for part, (tests, count) in grading.items()}
        passed = sum(v == "ok" for v in parts["reserved"]["outcomes"].values())
        results.append(dict(ex=case.name, arm=row["arm"], full_pass=all(p["passed"] for p in parts.values()),
                            reserved_passes=passed, tokens=row["tokens"], **parts))
        print(case.name, row["arm"], passed, "of 12 reserved sequences", flush=True)
    check(digest(path) == frozen, "submissions changed during grading")
    save(out/"end.json", dict(**freeze, grades=results, end=now()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--previous", type=Path)
    parser.add_argument("--retry-from", type=Path,
                        help="Freeze the baseline, rerun changed retries and use a fresh reserved seed")
    parser.add_argument("--binary", type=Path, default=BIN)
    parser.add_argument("--model", type=Path, default=Path.home()/
                        "Documents/Codex/Models/Qwen4-UB-Q4_K_XL/Qwen4-35B-A3B-UB-Q4_K_XL.gguf")
    parser.add_argument("--server", type=Path, default=Path("D:/Tools/llama-b13418/llama-server.exe"))
    parser.add_argument("--layers", type=int, default=12)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--live", action="store_true")
    mode.add_argument("--resume", action="store_true")
    mode.add_argument("--grade-only", action="store_true")
    args = parser.parse_args()
    out = args.out.resolve()
    judge = Judge()
    files = [Path(__file__).with_name(n) for n in ("generalization.py", "sequence_cases.py", "sandbox.py",
              "coordinated_feedback.py", "transfer_bundle.py", "trial.py", "scoped_edit.py")]
    files.extend([Path(__file__).resolve().parents[3]/"install/behavior_cases.py",
                  Path(__file__).resolve().parents[2]/"automation.py"])
    code = {p.name: digest(p) for p in files}
    if args.grade_only:
        check(load(out/"manifest.json")["code"] == code, "grader changed")
        return grade(out, judge)
    if not (args.live or args.resume):
        return controls(judge, 1234)
    if not args.previous:
        parser.error("supply the frozen baseline executable with --previous")
    binaries = {"before": args.previous.resolve(), "after": args.binary.resolve()}
    config = dict(code=code, binaries={k: digest(p) for k, p in binaries.items()},
                  model=digest(args.model), server=digest(args.server), layers=args.layers,
                  seed=43, temperature=0, completion_cap=1800)
    jobs = [(case, arm) for i, case in enumerate(SCENARIOS)
            for arm in (("after", "before") if i % 2 else ("before", "after"))]
    prior = {}
    if args.retry_from:
        path = args.retry_from / "attempts.jsonl"
        parent = load(args.retry_from / "manifest.json")
        check(all(parent[k] == v for k, v in config.items() if k != "code"), "changed study settings")
        check(all(parent["code"][name] == sha for name, sha in code.items()
                  if name not in ("generalization.py", "transfer_bundle.py")), "changed exercises or harness")
        config["parent"] = digest(path)
        check(config["parent"] == load(args.retry_from/"end.json")["submissions"], "changed submissions")
        saved = list(map(json.loads, path.read_bytes().splitlines()))
        check([(r["ex"], r["arm"]) for r in saved] == [(c.name, a) for c, a in jobs], "changed jobs")
        prior = {(r["ex"], r["arm"]): r for r in saved}
    if not args.resume:
        out.mkdir(exist_ok=False)
        save(out/"manifest.json", config)
        (out/"attempts.jsonl").touch()
    check(load(out/"manifest.json") == config and not (out/"end.json").exists(), "run changed or complete")
    completed = list(map(json.loads, (out/"attempts.jsonl").read_bytes().splitlines()))
    check([(r["ex"], r["arm"]) for r in completed] == [(c.name, a) for c, a in jobs[:len(completed)]],
          "invalid prefix")
    if len(completed) < len(jobs):
        check(not (out/"freeze.json").exists(), "cannot append after grading")
        logs = out / str(secrets.randbits(48))
        logs.mkdir()
        process, client, command = serve(args, logs)
        try:
            ready, _ = calibrate(client, process)
            check(ready["choices"][0]["message"]["content"].strip() == "READY", "calibration")
            save(logs/"server.json", dict(command=command))
            for case, arm in jobs[len(completed):]:
                public = case.public
                if arm == "after":
                    public += case.tests(case.examples, "Development")
                task = dict(ex=case.name, docs=case.spec, public=public, counts=[3 if arm == "before" else 6])
                saved = prior.get((case.name, arm))
                if saved and arm == "after" and len(saved["turns"]) == 2 and saved["turns"][1]["reason"] == "rejected":
                    adapter = FrozenFirst(client, saved["turns"])
                    row = coordinated_attempt(judge, adapter, task, case.source, binaries[arm])
                    check(adapter.calls == 2 and row["turns"][0]["after"] == saved["turns"][0]["after"],
                          "initial public result changed")
                    row["turns"][0]["replayed"] = True
                elif saved:
                    row = {k: v for k, v in saved.items() if k not in ("utc", "arm")}
                    for turn in row["turns"]:
                        turn["replayed"] = True
                else:
                    row = coordinated_attempt(judge, client, task, case.source, binaries[arm],
                                              show_regression=arm == "after")
                if arm == "after":
                    explore(judge, case, client, binaries[arm], row)
                emit(out/"attempts.jsonl", dict(arm=arm, **row))
                print(case.name, arm, row["kept"], row["tokens"], flush=True)
        finally:
            process.terminate()
            try:
                process.wait(10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
    grade(out, judge)


if __name__ == "__main__":
    main()
