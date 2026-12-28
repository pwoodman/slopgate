"""Independent client, state and specialist controls against a built server."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch
from types import SimpleNamespace

from automation import session, write

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "install"))
from behavior_cases import check_sequence, returned
import scoped_run


class Checks(unittest.TestCase):
    def test_staged_cancellation_and_file_limit_never_save(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve() / "project"
            root.mkdir()
            marker = root.parent / "running"
            subprocess.run([BINARY,"--root",root,"init"],check=True,capture_output=True)
            policy = root.parent / "policy.json"
            argv = ["python","-m","unittest","check_api"]
            defaults = json.loads((root / ".slopgate/policy.json").read_bytes())
            policy.write_text(json.dumps(dict(defaults,allowed_commands=[argv])))
            original = b"def price(n):\n    return n - 1\n"
            target = root / "price.py"
            target.write_bytes(original)
            caller = root / "check_api.py"
            caller.write_text("import time, unittest\nfrom pathlib import Path\nfrom price import price\n"
                              "class Public(unittest.TestCase):\n    def test_price(self):\n"
                              "        if price(4) == 5:\n"
                              f"            Path({str(marker)!r}).touch()\n"
                              "            time.sleep(25)\n        self.assertEqual(price(4),5)\n")
            stage = dict(argv=argv,require_isolation=False,
                         inputs=[dict(path=caller.name,hash=sha256(caller.read_bytes()).hexdigest())])
            args = dict(path=target.name,expected_hash=sha256(original).hexdigest(),full=True,
                        scoped=dict(stage=stage,edits=[dict(line=2,body="return n + 1")],
                                    invariants_to_preserve=["Keep the price interface"]))
            def frame(method, params, **extra):
                return json.dumps(dict(jsonrpc="2.0",method=method,params=params,**extra)) + "\n"
            env = {k:v for k,v in os.environ.items() if not k.startswith("SLOPGATE_")}
            env["SLOPGATE_POLICY"] = str(policy)
            with subprocess.Popen([BINARY,"--root",root,"serve"],cwd=root,env=env,
                                  stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True) as proc:
                try:
                    proc.stdin.write(frame("tools/call",dict(name="patch_exact",arguments=args,
                        _meta={"io.modelcontextprotocol/protocolVersion":"2026-07-28"}),id=1))
                    proc.stdin.flush()
                    deadline = time.monotonic()+30
                    while not marker.exists() and time.monotonic()<deadline and proc.poll() is None:
                        time.sleep(.02)
                    if not marker.exists():
                        out, _ = proc.communicate(timeout=10)
                        self.fail("Candidate did not start " + out[:600])
                    result, _ = proc.communicate(frame("notifications/cancelled",dict(requestId=1))+
                                                 frame("ping",{},id=2),timeout=12)
                    self.assertEqual(json.loads(result)["id"],2)
                finally:
                    if proc.poll() is None:
                        proc.kill()
                        proc.communicate()
            self.assertEqual(target.read_bytes(),original)
            for i in range(4095):
                (root/f"other_{i}.py").write_bytes(b"x = 0\n")
            with session(BINARY,root,policy,timeout=60) as (call,_,__):
                rejected = call("patch_exact",fail=True,**args)
                self.assertIn("4096",str(rejected))
                self.assertEqual(target.read_bytes(),original)

    def test_unapplied_session_recovers_once_and_requires_current_receipt(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            task = dict(target="f.py", caller="check.py", contract="API.md")
            write(root, {name: "before" for name in task.values()})
            digest = lambda text: sha256(text.encode()).hexdigest()
            report = dict(status="pending", attempts=0, version=digest("before"),
                          inputs=[[name, digest("before")] for name in ["check.py", "API.md"]])
            def invoke(cmd, cwd, env, stdout, timeout):
                (Path(env["SLOPGATE_SCOPED_REPORT"]) / "000001.json").write_text(json.dumps(report))
                return SimpleNamespace(stdout=b'{"type":"text","part":{"text":"Fixed"}}\n', returncode=0)
            with patch.object(scoped_run.subprocess, "run", invoke):
                for retry, runs in [(False, 1), (True, 2)]:
                    trial = scoped_run.run(root, {}, Path("stub"), "stub", "fix", task, retry)
                    self.assertEqual(trial["status"], "unused_proposal")
                    self.assertEqual(len(trial["attempts"]), runs)
            report.update(status="verified", attempts=1, version=digest("after"))
            verify = lambda: scoped_run.classify(root, task, report, [], 0)
            self.assertEqual(verify(), "unverified")
            (root / "f.py").write_bytes(b"after")
            self.assertEqual(verify(), "verified")
            (root / "API.md").write_bytes(b"changed")
            self.assertEqual(verify(), "unverified")
            for name, expected in [("provider.free-limit","provider_error"),("output-limit","output-limit"),
                                   ("compaction.failed", "compaction.failed")]:
                event = dict(type="error",error=dict(type=name))
                self.assertEqual(scoped_run.classify(root,task,report,[event],1),expected)

    def test_operation_trace_and_recovery(self):
        class Ledger:
            def __init__(self):
                self.units = 0
            def deposit(self, amount):
                self.units += amount
            def balance(self):
                return 0
        before = sys.getprofile()
        with self.assertRaisesRegex(AssertionError, r"Step 2 .*Operation Ledger.balance .*Last state change Ledger.deposit"):
            check_sequence(self, Ledger, 0,
                lambda n, op: (n + op, returned(None)) if op else (n, returned(n)),
                lambda obj, op: obj.deposit(op) if op else obj.balance(),
                lambda obj: obj.units, [4, 0], trace_calls=True)
        self.assertIs(sys.getprofile(), before)

    def test_compact_tools_preserve_constraints(self):
        with tempfile.TemporaryDirectory() as tmp, session(BINARY, Path(tmp)) as (_,send,__):
            tools = send("tools/list")["tools"]
            patch_tool, = [t for t in tools if t["name"]=="patch_exact"]
            p = patch_tool["inputSchema"]["properties"]
            self.assertEqual(p["scoped"]["properties"]["edits"]["maxItems"],12)
            self.assertIn("expected_hash",p["also"]["items"]["required"])
            self.assertLess(len(json.dumps(patch_tool,separators=(",",":")).encode()),4600)

    def test_type_script_and_go_challenges(self):
        cases = [
            ("price.ts","export function Price(x: number): number { return x * 2 }\n",
             "price.test.mjs","import {test} from 'node:test';import assert from 'node:assert';\n"
             "import {Price} from './price.ts';test('price',()=>assert(Price(3)===6));\n",
             "test('zero',()=>assert(Price(0)===0));\n","node --test --test-reporter=tap price.test.mjs",
             {"package.json":'{"type":"module"}'}),
            ("price.go","package price\nfunc Price(x int) int { return x * 2 }\n",
             "price_test.go",'package price\nimport "testing"\nfunc TestPrice(t *testing.T){if got:=Price(3); got != 6 {t.Errorf("got %d want 6",got)}}\n',
             'func TestZero(t *testing.T){if got:=Price(0); got != 0 {t.Errorf("got %d want 0",got)}}\n',
             "go test -json -count=1", {"go.mod":"module sample.test/price\n\ngo 1.22\n"})]
        for src, body, test, suite, extra, command, base in cases:
            with self.subTest(source=src), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                write(root, {src:body,test:suite,**base})
                with session(BINARY,root,timeout=100) as (call,_,__):
                    args=dict(path=src,argv=command.split(),function="Price",example=3)
                    self.assertEqual(call("challenge_tests",**args)["status"],"WEAK")
                    write(root,{test:suite+extra})
                    result=call("challenge_tests",**args)
                    self.assertEqual(result["status"],"DETECTED",result)
                    self.assertEqual((root/src).read_text(),body)
                    self.assertFalse((root/".slopgate/acceptance.json").exists())


if __name__ == "__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--binary",type=Path,required=True)
    BINARY=parser.parse_args().binary.resolve(strict=True)
    unittest.main(argv=[__file__],verbosity=2)
