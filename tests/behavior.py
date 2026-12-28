"""End-to-end capability tests, including untrusted and stale evidence controls."""
import argparse
import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path

from automation import session, check, write

TOOLS = """capture_behavior challenge_capability capability_map verify_behavior
check_test_stability find_coverage_gaps plan_repair check_redundancy audit_scope
check_performance export_knowledge verify_artifact""".split()
PUBLIC = "python -m unittest discover -s tests".split()
PRIVATE = "python -m unittest test_behavior".split()
SOURCE = "def double(x=2):\n    return x * 2\n"
TEST = """import unittest
from api import double
class Pricing(unittest.TestCase):
    def test_public(self):
        self.assertEqual(double(3),6)
"""
ORACLE = """import json, unittest
from pathlib import Path
from api import double
class Contract(unittest.TestCase):
    def test_private(self):
        self.assertEqual(double(3), 6, "hidden_verifier_marker")
        Path("behavior.json").write_text(json.dumps(dict(outputs=[double(0),double(3)],
            defaults={"x": double.__defaults__[0]}, exceptions=[],peak_bytes=128)))
"""


def sha(data):
    return hashlib.sha256(data).hexdigest()


def setup(binary, folder, private=ORACLE):
    root = folder / "project"
    root.mkdir()
    subprocess.run([binary, "--root", root, "init"], capture_output=True, check=True,
                   env={k: v for k, v in os.environ.items() if not k.startswith("SLOPGATE_")})
    write(root, {"api.py": SOURCE, "tests/test_api.py": TEST, "result.json": '{"count":2}'})
    oracle = folder / "oracle.py"
    oracle.write_text(private, encoding="utf8")
    cap = dict(name="pricing", path="api.py", function="double", verifier=str(oracle),
               sha256=sha(oracle.read_bytes()), argv=PRIVATE,
               cases=["test_behavior.Contract.test_private"], max_ms=30000, max_peak_bytes=200,
               artifacts={"result.json": sha((root/"result.json").read_bytes())})
    base = json.loads((root/".slopgate/policy.json").read_bytes())
    config = dict(base, allowed_commands=[PUBLIC, PRIVATE], capabilities=[cap])
    policy = folder / "operator.json"
    policy.write_text(json.dumps(config))
    return root, policy, oracle


def public(binary, folder):
    root, _, _ = setup(binary, folder)
    write(root, {"more.py": "from api import double\ndef helper(x): return double(x)\n"
                 "def copy(x): return double(x)\n",
                 "bad.js": "import {lost} from './gone'; export function f(){return lost()}",
                 "lib.js": "exports.total = function total(x){return x*2};",
                 "lib.test.js": "const test=require('node:test'),assert=require('node:assert/strict');"
                 "const lib=require('./lib');test('total',()=>{assert.equal(lib.total(3),6)});"})
    with session(binary, root) as (call, send, _):
        names = call("probe",kind="specialist",target="list")["available"]
        check(set(TOOLS).issubset(names), names)
        for tool in TOOLS:
            call("probe", kind="specialist", target=tool)
        page=send("tools/list")
        listed=[t["name"] for t in page["tools"]]
        while page.get("nextCursor"):
            page=send("tools/list", {"cursor":page["nextCursor"]})
            listed.extend(t["name"] for t in page["tools"])
        check(set(TOOLS).issubset(listed), listed)
        check(set(TOOLS).issubset(call("probe",kind="client_health")["tools"]), "paginated health")
        rows=call("capability_map",path="api.py")
        check(any(r.get("candidate")=="double" for r in rows["items"]),rows)
        check(call("find_coverage_gaps")["status"]=="UNVERIFIED", "inferred coverage")
        summary=call("export_knowledge",path="api.py")
        check((root/summary["saved"]).is_file(),summary)
        findings=call("check_redundancy",path="more.py")
        check({"duplicate_body","forwarding_wrapper"} <= {v["kind"] for v in findings["items"]},findings)
        audit=call("audit_scope",path="bad.js")
        check(any(r["kind"]=="unresolved_relative_import" for r in audit["items"]),audit)
        check(call("check_test_stability",argv=PUBLIC)["status"]=="STABLE","stability")
        for path, fn, cmd in [("api.py","double",PUBLIC),
                              ("lib.js","total","node --test --test-reporter=tap lib.test.js".split())]:
            before=(root/path).read_bytes()
            result=call("challenge_capability",path=path,function=fn,argv=cmd)
            check(result["status"]=="DETECTED" and not result["gate_evidence"],result)
            check(result["observed"]=={"path":path,"function":fn,"knockout_runs":2,"tests_failed_with_knockout":True},result)
            check("failed twice" in result["conclusion"],result)
            check(before==(root/path).read_bytes(),"mutated original")
        write(root,{"tests/test_api.py":TEST.replace("double(3)","6")})
        weak=call("challenge_capability",path="api.py",function="double",argv=PUBLIC)
        check(weak["status"]=="WEAK" and not weak["observed"]["tests_failed_with_knockout"] and "still passed" in weak["conclusion"],weak)
        write(root,{"tests/test_api.py":TEST.replace("double(3)","double(3)+0")})
        call("challenge_capability",path="api.py",function="double",argv=PUBLIC,fail=True)
        check(call("verify_artifact",path="result.json",sha256="a"*64)["status"]=="FAIL","artifact")
        call("capture_behavior",fail=True)


def contract(binary, folder):
    root, policy, oracle=setup(binary,folder)
    with session(binary, root, policy) as (call, _, __):
        call("begin_task", title="refactor", scope=["api.py","tests/test_api.py"], required_suites=[PUBLIC])
        report=call("capture_behavior")
        check(report["status"]=="PASS",report)
        call("capture_behavior",fail=True)
        check(call("verify_artifact",capability="pricing")["status"]=="PASS","pinned")
        write(root,{"api.py":SOURCE.replace("x=2","x=4")})
        report=call("verify_behavior")
        check(report["status"]=="FAIL" and not report["items"][0]["matches_contract"],report)
        plan=call("plan_repair")
        check(plan["failed"]==["pricing"] and plan["after_edit"]=={"name":"verify_behavior","arguments":{"capability":"pricing"}},plan)
        write(root,{"api.py":SOURCE.replace("x * 2","x + x"), "tests/test_api.py": TEST+"        self.assertEqual(double(0),0)\n"})
        check(call("run_smart",argv=PUBLIC)["status"]=="PASS","public suite")
        check(call("verify_behavior",capability="pricing")["status"]=="PASS","target")
        partial=call("verify_slop",full=True)
        check(partial["status"]=="UNVERIFIED" and "verify_behavior" in partial["next"],partial)
        check_path=root/".slopgate/behavior-check.json"
        partial_record=json.loads(check_path.read_bytes())
        partial_record["status"]="PASS"
        check_path.write_text(json.dumps(partial_record))
        check(call("verify_slop",full=True)["status"]!="PASS","edited partial record accepted")
        perf=call("check_performance")
        check(perf["items"][0]["performance"]["peak_bytes"]==128,perf)
        report=call("verify_behavior")
        check(report["status"]=="PASS" and report["full_verification"],report)
        verified=call("verify_slop",full=True)
        check(verified["status"]=="PASS",verified)
        check(call("finish_task")["status"]=="PASS","finish")
        write(root,{"result.json":"{"})
        invalid=call("verify_artifact",path="result.json",sha256=sha(b"{"))
        check(invalid["status"]=="FAIL" and not invalid["format_valid"],invalid)
        final=call("verify_behavior")
        check(final["status"]=="FAIL" and final["items"][0]["artifact_mismatch"],final)
        write(root,{"result.json":'{"count":2}'})
        check(call("verify_behavior")["status"]=="PASS","restore artifact")
        check(call("verify_slop",full=True)["status"]=="PASS","renew evidence")
        oracle.write_text("changed")
        call("finish_task",fail=True)
        check(call("check_test_stability")["status"]=="UNVERIFIED","drifted verifier")
        oracle.write_text(ORACLE,encoding="utf8")
        write(root,{"api.py":SOURCE.replace("x * 2","x + 3")})
        check(call("verify_slop",full=True)["status"]!="PASS","stale")
        check(call("verify_behavior")["status"]=="FAIL","partial")
        baseline = root / ".slopgate/behavior.json"
        baseline.write_text("{}")
        call("verify_behavior", fail=True)
        check(not (root/"test_behavior.py").exists(),"exposed hidden tests")
        for f in (root/".slopgate").rglob("*"):
            if f.is_file():
                check(b"hidden_verifier_marker" not in f.read_bytes(),f)


def negative(binary, folder):
    root,policy,oracle=setup(binary,folder,ORACLE.replace("self.assertEqual(double(3)", "self.assertEqual(6"))
    with session(binary, root, policy) as (call, _, __):
        call("begin_task", title="weak", scope=["api.py"])
        report=call("find_coverage_gaps")
        check(report["status"]=="WEAK",report)
        check(call("capture_behavior")["status"]=="WEAK","weak frozen")
        call("verify_behavior",fail=True)
        write(root,{"api.py": SOURCE+"# edited\n"})
        call("capture_behavior",fail=True)


    (root/".slopgate/policy.json").write_bytes(policy.read_bytes())
    proc=subprocess.run([binary,"--root",root,"serve"],input="",text=True,capture_output=True,
                        env={k:v for k,v in os.environ.items() if not k.startswith("SLOPGATE_")},timeout=15)
    check(proc.returncode and "workspace_policy" in proc.stderr,proc)


def graph(binary,folder):
    root,policy,oracle=setup(binary,folder)
    config=json.loads(policy.read_bytes())
    other=folder/"secondary.py"
    other.write_text(ORACLE.replace("from api import double","from base import double"))
    write(root,{"base.py":SOURCE})
    primary=config["capabilities"][0]
    config["capabilities"].append(dict(primary,name="base",path="base.py",verifier=str(other),
                                        sha256=sha(other.read_bytes())))
    primary["requires"]=["base"]
    policy.write_text(json.dumps(config))
    with session(binary,root,policy) as (call,_,__):
        call("begin_task",title="shared change",scope=["base.py"])
        mapping=call("capability_map",capability="pricing")
        check(mapping["items"][0]["requires"]==["base"],mapping)
        check(str(oracle) not in str(mapping),"exposed private location")
        write(root,{"base.py":SOURCE.replace("x * 2","x + x")})
        plan=call("plan_repair")
        check(set(plan["targeted"])=={"pricing","base"},plan)
        (root/"base.py").unlink()
        audit=call("audit_scope",capability="pricing")
        check(any(r["kind"]=="missing_dependency" for r in audit["items"]),audit)


def unstable(binary,folder):
    root,policy,_=setup(binary,folder,ORACLE.replace("outputs=[double(0)", "outputs=[str(Path.cwd())"))
    with session(binary, root, policy) as (call, _, __):
        call("begin_task",title="unstable",scope=["api.py"])
        result=call("check_test_stability",capability="pricing")
        check(result["status"]=="UNVERIFIED" and "Unstable" in result["items"][0]["reason"],result)
        check(call("capture_behavior")["status"]=="UNVERIFIED","unstable baseline sealed")


def budget(binary,folder):
    root,policy,_=setup(binary,folder)
    config=json.loads(policy.read_bytes())
    config["capabilities"][0]["max_peak_bytes"]=127
    policy.write_text(json.dumps(config))
    with session(binary,root,policy) as (call,_,__):
        call("begin_task",title="budget",scope=["api.py"])
        check(call("capture_behavior")["status"]=="PASS","budget control")
        for _ in range(3):
            result=call("check_performance")
            check(result["status"]=="FAIL" and not result["items"][0]["performance"]["within_budget"],result)
        check(call("plan_repair")["status"]=="STOP","did not stop after repeats")
        write(root,{"api.py":SOURCE+"# new input\n"})
        check(call("plan_repair")["status"]=="PLAN","stale retry decision")


def javascript(binary,folder):
    root,policy,oracle=setup(binary,folder)
    oracle.write_text("""const test=require('node:test');
const assert=require('node:assert/strict');
const {total}=require('./price');
test('price',()=>{
 assert.equal(total(3),6);
 require('node:fs').writeFileSync('behavior.json',JSON.stringify({
   outputs:[total(2)],defaults:{},exceptions:[]
 }));
});
""")
    write(root,{"price.js":"exports.total = function total(x){return x*2};\n"})
    cmd="node --test --test-reporter=tap behavior.test.js".split()
    config=json.loads(policy.read_bytes())
    approved=sha(json.dumps(dict(outputs=[5],defaults={},exceptions=[]),
                            sort_keys=True,separators=(",",":")).encode())
    config["allowed_commands"].append(cmd)
    config["capabilities"]=[dict(name="price",path="price.js",function="total",verifier=str(oracle),
                                 sha256=sha(oracle.read_bytes()),argv=cmd,cases=["behavior.test.js:price"],
                                 approved_observation=approved)]
    policy.write_text(json.dumps(config))
    with session(binary,root,policy) as (call,_,__):
        call("begin_task",title="approved change",scope=["price.js"])
        report=call("capture_behavior")
        check(report["status"]=="PASS",report)
        check(call("verify_behavior")["status"]=="FAIL","approved target missing")
        write(root,{"price.js":"exports.total = function total(x){return x+3};\n"})
        result=call("verify_behavior")
        check(result["status"]=="PASS",result)


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--binary",type=Path,required=True)
    parser.add_argument("--out",type=Path,required=True)
    opts=parser.parse_args()
    binary=opts.binary.resolve()
    results={}
    for test in (public,contract,negative,graph,unstable,budget,javascript):
        with tempfile.TemporaryDirectory() as d:
            test(binary,Path(d))
        results[test.__name__]="PASS"
        print(test.__name__,"PASS",flush=True)
    opts.out.write_text(json.dumps(dict(binary_sha256=sha(binary.read_bytes()),checks=results),indent=2)+"\n")
