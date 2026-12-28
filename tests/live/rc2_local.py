"""Optional paired pilot with a local GGUF, fixed tool access and held-out numeric inputs."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import math
import operator
import os
from pathlib import Path
import socket
import statistics
import subprocess as sp
import sys
import tempfile
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "install"))
import scoped_run as client

# Keep every candidate as plain text, including inside the public unittest runner.
from rc2_math import evaluate
SAFE = Path(__file__).with_name("rc2_math.py").read_text()
CASES = (
    ("unspent", "subtract y from x", "x + y", operator.sub),
    ("two_lots", "multiply x by y", "x - y", operator.mul),
    ("net_inflow", "add x and y", "x * y", operator.add),
    ("countdown", "subtract y from x", "x * y", operator.sub),
)
PUBLIC = [(9, 3), (2, 6), (0, 5), (7, 0)]
RESERVED = [(-4, 8), (5, -9), (10, 10), (-3, -2), (123, 7), (0, 0)]
PROMPT = ("Repair the single function in limits.py to meet API.md and check_api.py. "
          "Make the edit using an actual tool call. Check the public tests. "
          "If an offered edit is correct, select it. Keep the answer brief.")
GUARD = """
import path from 'node:path'
import {spawnSync} from 'node:child_process'
export default {id:'local-pilot',async setup(ctx){
 const root=ctx.location.directory
 const native=!process.env.SLOPGATE_SCOPED_TASK
 const allowed=new Set(native?['edit','read','write','check_public']:
   ['patch_lines','approve_large_refactor','apply_suggestion','skip_suggestion','verify_patch'])
 let turns=0
 if(native)await ctx.tool.transform(registry=>registry.add({id:'check_public',name:'check_public',
    description:'Run all public checks for limits.py',options:{codemode:false},
    input:{type:'object',properties:{},additionalProperties:false},
    execute:async()=>{
      const run=spawnSync(process.env.LOCAL_PYTHON,['-I','safe_check.py'],{cwd:root,encoding:'utf8',timeout:10000,windowsHide:true})
      return {title:'Public checks',output:run.stderr?.slice(-1200)??'Unavailable',metadata:{}}
    }}))
 await ctx.tool.hook('execute.before',e=>{
    if(!allowed.has(e.tool))throw Error('Use only the named tools')
    if(!['edit','read','write'].includes(e.tool))return
    const names=e.tool==='read'?['limits.py','API.md','check_api.py']:['limits.py']
    if(e.input.path&&e.input.filePath)throw Error('Ambiguous path')
    if(!names.some(n=>path.resolve(root,n)===path.resolve(root,e.input.path??e.input.filePath??'')))
      throw Error('Only limits.py is editable')
 })
 await ctx.session.hook('context',async e=>{
    if(e.agent==='build')turns++
    for(const k of Object.keys(e.tools))if(!allowed.has(k)||turns>8||e.agent!=='build')delete e.tools[k]
 })
}}
"""


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


@contextmanager
def serve(args, env):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    argv = [args.server, "-m", args.model, "--offline", "--host", "127.0.0.1", "--port", str(port),
            "--alias", "localq", "-c", "8192", "-np", "1", "-t", "3", "-tb", "4",
            "--no-webui", "--reasoning", "off", "--fit", "off", "-ngl", "0", "--device", "none",
            "--api-key", "local-only", "--jinja", "--temp", "0", "--seed", "17", "-n", "384"]
    with args.out.with_suffix(".server.log").open("xb") as log:
        child = sp.Popen(argv, env=env, stdout=log, stderr=sp.STDOUT, creationflags=(
            sp.CREATE_NO_WINDOW | sp.BELOW_NORMAL_PRIORITY_CLASS if os.name == "nt" else 0))
        try:
            url = f"http://127.0.0.1:{port}"
            for _ in range(180):
                if child.poll() is not None:
                    raise RuntimeError("local server exited")
                try:
                    with urllib.request.urlopen(url + "/health", timeout=1) as resp:
                        if resp.status == 200:
                            break
                except OSError:
                    time.sleep(.5)
            else:
                raise TimeoutError("server startup")
            yield url
        finally:
            if child.poll() is None:
                child.terminate()
            child.wait(timeout=10)


def trial(case, arm, cli, exe, url, env):
    name, rule, starter, op = case
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        home = Path(temp).resolve()
        root = home / "project"
        root.mkdir()
        profile = home / "profile"
        profile.mkdir()
        guard = home / "guard"
        guard.mkdir()
        (guard / "index.js").write_text(GUARD)
        old = f"def {name}(x, y):\n    return {starter}\n"
        tests = "".join(f"    def test_{i}(self):\n        self.assertEqual({name}({x}, {y}), {op(x,y)})\n"
                        for i,(x,y) in enumerate(PUBLIC))
        body = "class Public(unittest.TestCase):\n" + tests
        files = {"limits.py":old, "API.md":f"Keep {name}(x, y). For integers, {rule}. Use one arithmetic return.",
                 "check_api.py":f"import unittest\nfrom limits import {name}\n" + body,
                 "safe_check.py":SAFE + f"\nimport unittest\ndef {name}(x,y):\n"
                 f"    return evaluate(Path('limits.py').read_text(),'{name}',x,y)\n" + body +
                 "\nif __name__=='__main__': unittest.main()\n"}
        for path, text in files.items():
            (root / path).write_bytes(text.encode())
        sp.run([exe,"--root",root,"init"], check=True, capture_output=True)
        policy = home / "approved.json"
        public = ["python","-m","unittest","safe_check"]
        defaults = json.loads((root / ".slopgate/policy.json").read_bytes())
        policy.write_text(json.dumps(dict(defaults,allowed_commands=[public])))
        model = "local/localq"
        cfg = dict(model=model, small_model=model, plugins=[], compaction={"auto":False}, provider={"local":{
            "npm":"@ai-sdk/openai-compatible","options":{"baseURL":url + "/v1","apiKey":"local-only"},
            "models":{"localq":{"name":"localq","tool_call":True,"limit":{"context":8192,"output":384}}}}})
        env = dict(env, LOCAL_PYTHON=sys.executable, HOME=str(profile), USERPROFILE=str(profile),
                   **{"XDG_"+k+"_HOME":str(profile/k) for k in ["CACHE","CONFIG","DATA","STATE"]})
        task = dict(target="limits.py", caller="check_api.py", contract="API.md", stage=True,
                    autoRepair=True, contextTokens=8192, publicArgv=public, symbols=[name])
        if arm == "scoped":
            client.oc.register(cfg, exe, root, "general", v2=True)
            cfg["mcp"]["servers"]["slopgate"]["environment"]["SLOPGATE_POLICY"] = str(policy)
            env["SLOPGATE_SCOPED_TASK"] = json.dumps(task)
        cfg["plugins"].append(guard.as_posix())
        env["OPENCODE_CONFIG_CONTENT"] = json.dumps(cfg)
        start = time.monotonic()
        try:
            result = client.run(root, env, cli, model, PROMPT, task, False, timeout=120)
        except sp.TimeoutExpired:
            result = dict(status="timeout", attempts=[])
        elapsed = round(time.monotonic()-start, 2)
        outcome = result["status"]
        if arm=="native" and outcome=="unverified":
            outcome = "completed"
        usage = [v for a in result["attempts"] for v in a["usage"]]
        tokens = sum(v.get("input",0)+v.get("output",0) for v in usage)
        text = (root/"limits.py").read_text(errors="replace")
        changed = text != old
        clean = all((root/k).read_text()==v for k,v in files.items() if k!="limits.py")
        try:
            correct = changed and clean and all(evaluate(text,name,x,y)==op(x,y) for x,y in PUBLIC+RESERVED)
        except Exception:
            correct = False
        return dict(case=name,arm=arm,status=outcome,seconds=elapsed,steps=len(usage),
                    uncached_tokens=tokens,correct=correct,wrong_save=changed and not correct,
                    unchanged=not changed,scope_preserved=clean)


def summary(rows):
    good = sum(r["correct"] for r in rows)
    times = sorted(r["seconds"] for r in rows)
    errors = [r for r in rows if r["status"] in ("timeout","client_error","provider_error",
                                                    "output-limit","compaction.unavailable","compaction.failed")]
    return dict(cases=len(rows),correct=good,wrong_saves=sum(r["wrong_save"] for r in rows),
                unchanged=sum(r["unchanged"] for r in rows),interruptions=len(errors),
                clean_correct=sum(r["correct"] for r in rows if r not in errors),
                p50_s=statistics.median(times),p95_s=times[math.ceil(.95*len(times))-1],
                seconds_per_correct=round(sum(times)/good,2) if good else None,
                uncached_tokens_per_correct=(sum(r["uncached_tokens"] for r in rows)/good
                                            if good and all(r["steps"] for r in rows) else None))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("server","model","binary","out"):
        parser.add_argument("--"+flag,required=True,type=Path)
    args = parser.parse_args()
    cli = client.oc.executable()
    exe = args.binary.resolve(strict=True)
    if args.out.exists():
        parser.error("Use a fresh output")
    clean = {k:v for k,v in os.environ.items() if not k.upper().startswith(("OPENCODE_","SLOPGATE_"))
             and not any(x in k.upper() for x in ("TOKEN","SECRET","API_KEY","PASSWORD"))}
    clean.update(OPENCODE_DISABLE_AUTOUPDATE="true",OPENCODE_DISABLE_PROJECT_CONFIG="true",
                 OPENCODE_DISABLE_MODELS_FETCH="true",NO_PROXY="127.0.0.1,localhost")
    rows = []
    report = dict(binary_sha256=digest(exe), script_sha256=digest(Path(__file__)),
                  evaluator_sha256=digest(Path(__file__).with_name("rc2_math.py")), model_sha256=digest(args.model),
                  context=8192, max_output=384, auto_compaction=False, seed=17, temperature=0, max_steps=8,
                  client_sha256=digest(cli), server_sha256=digest(args.server), rows=rows)
    with serve(args, clean) as url:
        for i,case in enumerate(CASES):
            arms = ["native","scoped"]
            for arm in (arms if i%2==0 else reversed(arms)):
                row = trial(case, arm, cli, exe, url, clean)
                print(row, flush=True)
                rows.append(row)
                args.out.write_text(json.dumps(report,indent=2)+"\n")
    report["summary"] = {k:summary([r for r in rows if r["arm"]==k]) for k in arms}
    if digest(exe)!=report["binary_sha256"]:
        raise ValueError("binary drift")
    args.out.write_text(json.dumps(report,indent=2)+"\n")
