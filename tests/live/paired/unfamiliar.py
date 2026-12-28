"""Paired, public-only repair with new APIs. No reserved tests in the solver workspace."""
import argparse
import json
import secrets
import subprocess
import tempfile
from pathlib import Path

from generalization import test
from transfer_bundle import coordinated_attempt
from trial import BIN, Judge, calibrate, check, digest, emit, load, now, save, serve, session, write
from unfamiliar_cases import CASES


def lookup(binary, case):
    with tempfile.TemporaryDirectory() as temp, session(binary, Path(temp), timeout=90) as (call, _, __):
        write(Path(temp), {"API.md": f"# {case.query}\n\n{case.spec}\n\n# End\n"})
        result = call("find_docs", query=case.query, network=False)
    hits = result["result"]["hits"]
    excerpt = hits[0]["excerpt"] if hits else ""
    prefix = excerpt.removeprefix(f"# {case.query}").strip()
    # Both models get exactly the same complete text. Measure retrieval independently.
    return dict(query=case.query, response=result, retrieved_summary=prefix.startswith(case.spec[:40]),
                full_contract=case.spec in excerpt)


def grade(out, judge):
    rows = list(map(json.loads, (out/"attempts.jsonl").read_bytes().splitlines()))
    frozen = digest(out/"attempts.jsonl")
    check([(r["ex"], r["arm"]) for r in rows] == [(c.name, a) for c, a in jobs()], "incomplete jobs")
    if not (out/"freeze.json").exists():
        save(out/"freeze.json", dict(seed=secrets.randbits(64), utc=now(), submissions=frozen))
    lock = load(out/"freeze.json")
    check(lock["submissions"] == frozen, "attempts changed")
    grades, controls = [], {}
    for case in CASES:
        reserved = case.reserved(lock["seed"])
        reference = test(judge, case, case.reference, reserved, 12)
        starter = test(judge, case, case.source, reserved, 12)
        check(reference["passed"] and not starter["passed"], (case.name, reference["log"]))
        controls[case.name] = dict(reserved=reserved, reference=reference, starter=starter)
        for row in rows:
            if row["ex"] != case.name:
                continue
            public = test(judge, case, row["source"], case.public, 3)
            check(public["outcomes"] == row["after"], "public grade changed")
            held = test(judge, case, row["source"], reserved, 12)
            passes = sum(v == "ok" for v in held["outcomes"].values())
            grades.append(dict(ex=case.name, arm=row["arm"], public=public, held=held, passes=passes,
                               complete=held["passed"] and public["passed"]))
            print(case.name, row["arm"], passes, "of 12", flush=True)
    check(digest(out/"attempts.jsonl") == frozen, "changed while grading")
    save(out/"end.json", dict(**lock, end=now(), grades=grades, controls=controls))


def jobs():
    return [(c, arm) for i, c in enumerate(CASES)
            for arm in (("after", "before") if i % 2 else ("before", "after"))]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--previous", type=Path)
    parser.add_argument("--binary", type=Path, default=BIN)
    parser.add_argument("--model", type=Path, default=Path.home()/
                        "Documents/Codex/Models/Qwen4-UB-Q4_K_XL/Qwen4-35B-A3B-UB-Q4_K_XL.gguf")
    parser.add_argument("--server", type=Path, default=Path("D:/Tools/llama-b13418/llama-server.exe"))
    parser.add_argument("--layers", type=int, default=12)
    modes = parser.add_mutually_exclusive_group()
    for mode in ("live", "resume", "grade-only"):
        modes.add_argument("--"+mode, action="store_true")
    args = parser.parse_args()
    judge = Judge()
    out = args.out.resolve()
    files = [Path(__file__).with_name(n+".py") for n in
             ("unfamiliar", "unfamiliar_cases", "generalization", "sandbox", "trial", "scoped_edit",
              "coordinated_feedback", "transfer_bundle")]
    files.append(Path(__file__).resolve().parents[2]/"automation.py")
    code = {p.name: digest(p) for p in files}
    if args.grade_only:
        check(load(out/"manifest.json")["code"] == code, "changed harness")
        return grade(out, judge)
    if not (args.live or args.resume):
        for case in CASES:
            for tests, count in [(case.public, 3), (case.reserved(0), 12)]:
                check(test(judge, case, case.reference, tests, count)["passed"], case.name)
                check(not test(judge, case, case.source, tests, count)["passed"], case.name)
            print(case.name, "controls passed", flush=True)
        return
    if not args.previous:
        parser.error("provide --previous")
    binaries = dict(before=args.previous.resolve(), after=args.binary.resolve())
    config = dict(code=code, binaries={a: digest(p) for a,p in binaries.items()}, model=digest(args.model),
                  server=digest(args.server), layers=args.layers, seed=43, temperature=0, completion_cap=1800)
    path = out/"attempts.jsonl"
    if args.live:
        out.mkdir(exist_ok=False)
        save(out/"manifest.json", config)
        path.touch()
    check(load(out/"manifest.json") == config and not (out/"end.json").exists(), "study changed or complete")
    rows = list(map(json.loads, path.read_bytes().splitlines()))
    check([(r["ex"],r["arm"]) for r in rows] == [(c.name,a) for c,a in jobs()[:len(rows)]], "invalid prefix")
    if len(rows) < len(jobs()):
        check(not (out/"freeze.json").exists(), "frozen study")
        logs = out / str(secrets.randbits(48))
        logs.mkdir()
        proc,client,cmd = serve(args,logs)
        try:
            ready,_ = calibrate(client,proc)
            check(ready["choices"][0]["message"]["content"].strip()=="READY","calibration")
            save(logs/"server.json", dict(command=cmd))
            for case,arm in jobs()[len(rows):]:
                evidence = lookup(binaries[arm], case)
                task = dict(ex=case.name, docs=case.spec, public=case.public, counts=[3])
                result = coordinated_attempt(judge,client,task,case.source,binaries[arm])
                emit(path,dict(arm=arm,lookup=evidence,**result))
                print(case.name,arm,result["kept"],result["tokens"],flush=True)
        finally:
            proc.terminate()
            try:
                proc.wait(10)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
    grade(out,judge)


if __name__ == "__main__":
    main()
