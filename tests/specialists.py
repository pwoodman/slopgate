"""Black-box contract, independent acceptance, challenge and lifecycle tests."""
import argparse
import hashlib
import json
import os
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from automation import session, check, write
from paired_gate import CASES


def sha(data):
    return hashlib.sha256(data).hexdigest()


def fixtures(language):
    if language == "py":
        src, public, trusted = "units.py", "tests/test_public.py", "checks/test_oracle.py"
        cmd = "python -m unittest discover -s tests".split()
        independent = "python -m unittest discover -s checks".split()
        case_id = "test_oracle.Contract.test_units"

        def code(expr):
            return f"def units(x):\n    return {expr}\n"

        def suite(inp, answer):
            return ("import unittest\nfrom units import units\nclass Contract(unittest.TestCase):\n"
                    f"    def test_units(self):\n        self.assertEqual(units({inp}),{answer})\n")
    else:
        src, public, trusted = "units.js", "units.test.js", "oracle.test.js"
        cmd = "node --test --test-reporter=tap units.test.js".split()
        independent = [*cmd[:-1], trusted]
        case_id = trusted + ":oracle"

        def code(expr):
            return f"module.exports = x => {expr};\n"

        def suite(inp, answer):
            return ("const test=require('node:test');const assert=require('node:assert/strict');"
                    "const units=require('./units');\n"
                    f"test('oracle',()=>{{assert(units({inp})==={answer})}});\n")

    return src, public, trusted, cmd, independent, case_id, code, suite


def acceptance(binary, language, case, valid, folder, base, wrong_id=False):
    name, good, partial, x, y, hidden, expected = case
    src, public, oracle, cmd, independent, case_id, code, suite = fixtures(language)
    root = folder / "app"
    root.mkdir()
    write(root, {src: code("x"), oracle: suite(hidden, expected)})
    rule = dict(requirements=[name], argv=independent,
                files={oracle: sha((root / oracle).read_bytes())},
                cases=["missing.case" if wrong_id else case_id])
    policy = folder / "operator.json"
    policy.write_text(json.dumps(dict(base, allowed_commands=[cmd, independent], acceptance_tests=[rule])))
    with session(binary, root, policy) as (call, _, _):
        start = call("begin_task", title="implement " + name, requirements=[name],
                     scope=[src, public], required_suites=[cmd], strict_repair=True)
        check(start["independent_suites"] == 1, start)
        if wrong_id:
            trace = root / ".slopgate/trace.jsonl"
            before = trace.read_bytes()
            rejected = call("begin_task", title="wrong requirement", requirements=["other"], fail=True)
            check(rejected["code"] == "acceptance_coverage", rejected)
            check(trace.read_bytes() == before, "rejected task replaced the active trace")
        write(root, {src: code(good if valid else partial), public: suite(x, y)})
        first = call("run_smart", argv=cmd, verify=True, finish=True, full=True)
        check(first["exit"] == 0 and first["command_status"] == "PASS"
              and first["status"] != "PASS" and not first.get("finish")
              and independent in first["verification"]["missing_suites"], first)
        checked = call("check_acceptance")
        wanted = "UNVERIFIED" if wrong_id else "PASS" if valid else "FAIL"
        check(checked["status"] == wanted, checked)
        report = call("verify_slop", full=True)
        ok = valid and not wrong_id
        check((report["status"] == "PASS") == ok, report)
        receipt = call("finish_task", fail=not ok)
        check((receipt["status"] == "PASS") == ok, receipt)
        check((root / ".slopgate/acceptance.json").exists() == ok, receipt)
        if ok and case == CASES[0]:
            write(root, {oracle: suite(x, y)})
            changed = call("check_acceptance", fail=True)
            check(changed["code"] == "acceptance_drift", changed)
            check(call("finish_task", fail=True)["status"] != "PASS", "stale finish")
    return dict(language=language, case=name, correct=valid, wrong_id=wrong_id,
                public_pass=True, independent=checked["status"], accepted=ok)


def challenges(binary, root, lang):
    src, public, _, cmd, _, _, code, suite = fixtures(lang)
    write(root, {src: code("x*2"), public: suite(3, 6)})
    with session(binary, root) as (call, _, _):
        call("begin_task", title="double", scope=[src, public])
        check(call("check_acceptance")["status"] == "UNVERIFIED", "self approval")
        args = dict(path=src, argv=cmd, example=3)
        weak = call("challenge_tests", **args)
        check(weak["status"] == "WEAK" and weak["survivors"] > 0 and
              any(v["input"] == 0 and v["other"] == 3 and v["current"] == 0
                  and v["status"] == "SURVIVED" for v in weak["variants"]), weak)
        if lang == "py":
            extra = "    def test_other(self):\n        self.assertEqual(units(0),0)\n"
        else:
            extra = "test('other',()=>{assert(units(0)===0)});\n"
        write(root, {public: suite(3, 6) + extra})
        strong = call("challenge_tests", **args)
        check(strong["status"] == "DETECTED" and not strong["survivors"], strong)
        check((root / src).read_text() == code("x*2"), "source changed")
        check(not (root / ".slopgate/acceptance.json").exists(), "mutant acceptance")
        verify = call("verify_slop", full=True)
        check(verify.get("test_log") is None, verify)
        return dict(language=lang, weak=weak, strong=strong)


def probes(binary, root):
    write(root, {"api.py": "def run(value): return value\n", "client.py": "from api import run\nrun(value=1)\n"})
    with session(binary, root) as (call, _, _):
        hidden = call("probe", kind="specialist", target="list")["available"]
        for name in ("challenge_tests", "check_callers", "check_acceptance"):
            check(name in hidden, hidden)
            call("probe", kind="specialist", target=name)
        plain = call("probe", kind="client_health")
        check(not plain["build_compared"] and plain["protocol"] == "2025-11-25", plain)
        health = call("probe", kind="client_health", target=sha(binary.read_bytes())[:12],
                      sample="2025-11-25")
        check(health["status"] == "OK" and "check_callers" in health["tools"], health)
        stale = call("probe", kind="client_health", target="c45874f3c6e9")
        check(stale["issues"] == ["build_mismatch"], stale)
        mismatch = call("probe", kind="client_health", target="9.0.0", sample="old")
        check(set(mismatch["issues"]) == {"outdated_build", "protocol_mismatch"}, mismatch)
        call("begin_task", title="change API", scope=["api.py"])
        write(root, {"api.py": "def run(amount): return amount\n"})
        report = call("check_callers")
        check(report["blocking"] == 1 and report["findings"][0]["path"] == "client.py", report)
        write(root, {"client.py": "from api import run\nrun(amount=1)\n"})
        check(call("check_callers")["status"] == "NO_FINDINGS", "stale caller")
        write(root, {"lib.ts":"export function read(id:number){return id;}\n","user.ts":"import {read as get} from './lib'; get(1);\n"})
        call("begin_task", title="type signature", scope=["lib.ts"])
        write(root, {"lib.ts":"export function read(id:number,name:string){return name;}\n"})
        report = call("check_callers")
        check(report["total"] == 1 and report["findings"][0]["path"] == "user.ts", report)
        write(root, {"user.ts":"import {read as get} from './lib'; get(1,'label');\n"})
        check(call("check_callers")["total"] == 0, "stale TS finding")
        examples = [
            ("A.cs", "class Actor:MonoBehaviour{void Awake(){bus.Tick += Run;} void OnDestroy(){bus.Draw -= Run;}}", {"unity_event"}),
            ("A.cs", "class Actor:MonoBehaviour{void Awake(){bus.Tick += Run;} void OnDestroy(){bus.Tick -= Run;}}", set()),
            ("N.gd", "extends Node\nfunc _ready():\n    bus.tick.connect(move)\nfunc _exit_tree():\n    bus.tick.disconnect(other)\n", {"godot_signal"}),
            ("N.gd", "extends Node\nfunc _ready():\n    bus.tick.connect(move)\nfunc _exit_tree():\n    bus.tick.disconnect(move)\n", set()),
            ("scene.js", "const mat=new THREE.MeshBasicMaterial(); const id=requestAnimationFrame(render); other.dispose();cancelAnimationFrame(other);", {"three_resource", "three_loop"}),
            ("scene.js", "const mat=new THREE.MeshBasicMaterial(); const id=requestAnimationFrame(render); mat.dispose();cancelAnimationFrame(id);", set()),
            ("scene.js", "const r=new THREE.WebGLRenderer(); r.setAnimationLoop(draw);r.setAnimationLoop(null);r.dispose();", set()),
        ]
        for path, source, expected in examples:
            write(root, {path: source})
            row = call("probe", kind="lifecycle", target=path)
            check({v["check"] for v in row["items"]} == expected, (path, row))
    return dict(version=health["version"], lifecycle=len(examples), health="PASS", callers="PASS")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--all", action="store_true")
    args = parser.parse_args()
    binary = args.binary.resolve()
    report = dict(binary_sha256=sha(binary.read_bytes()), challenges=[], rows=[])
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        subprocess.run([binary, "--root", root, "init"], check=True, capture_output=True,
                       env={k: v for k, v in os.environ.items() if not k.startswith("SLOPGATE_")})
        base = json.loads((root / ".slopgate/policy.json").read_bytes())
        report.update(probes(binary, root))
        print("health callers lifecycle PASS", flush=True)
    jobs = []
    for lang in ("py", "js"):
        with tempfile.TemporaryDirectory() as d:
            report["challenges"].append(challenges(binary, Path(d), lang))
            print(lang, "challenge PASS", flush=True)
        with tempfile.TemporaryDirectory() as d:
            report["rows"].append(acceptance(binary, lang, CASES[0], True, Path(d), base, True))
        for case in CASES if args.all else CASES[:1]:
            for valid in (True, False):
                jobs.append((lang, case, valid))

    def evaluate(job):
        lang, case, valid = job
        with tempfile.TemporaryDirectory() as d:
            return acceptance(binary, lang, case, valid, Path(d), base)

    with ThreadPoolExecutor(max_workers=3 if args.all else 1) as pool:
        for row in pool.map(evaluate, jobs):
            report["rows"].append(row)
            print(row["language"], row["case"], row["correct"], "PASS", flush=True)
    args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
