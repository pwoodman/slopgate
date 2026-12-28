"""Local-only Qwen experiment. No general shell or write tools exposed to the model."""
import argparse, contextlib, datetime, hashlib, http.client, json, os, platform
import socket, subprocess, sys, tempfile, threading, time, traceback
from collections import Counter
from pathlib import Path
from cases import D, schema, case, plan, grade, read, sha
from sources import ROOT, EXERCISES, fixtures, WASI
from sandbox import Judge
from cases import holdout
from routing import prompt, parse, route, hint, smoke, SMOKE
import psutil
sys.path.insert(0,str(ROOT/"tests"))
from automation import write, session, check

BIN=ROOT/"target/release/slopgate.exe"
MODEL="qwen4-35b-a3b"
MCP={"probe","capability_map","challenge_capability"}
CMD="python -m unittest discover -s tests".split()
BLOCKED={
    "swe_bench_pro":"No configured container sandbox for the repository tests",
    "swe_bench_verified":"No configured Docker runtime for the SWE-bench harness",
    "terminal_bench":"No configured Harbor sandbox",
    "osworld":"No provisioned resettable desktop VM or visual agent"
}
def digest(p):
    with p.open("rb") as f:return hashlib.file_digest(f,"sha256").hexdigest()
def now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()
def save(path,data):
    tmp=path.with_suffix(".partial")
    tmp.write_text(json.dumps(data,indent=2,ensure_ascii=False),encoding="utf8")
    tmp.replace(path)
def emit(path,data):
    with path.open("a",encoding="utf8") as f:
        f.write(json.dumps(dict(utc=now(),**data),ensure_ascii=False)+"\n")
        f.flush()
        os.fsync(f.fileno())
def load(path):
    return json.loads(path.read_bytes())
def strip(text):
    text=text.strip()
    if text.startswith("\x60\x60\x60") and text.endswith("\x60\x60\x60"):
        return text.partition("\n")[2][:-3].strip()
    return text

def invoke(send,c,name,args):
    # Only benchmark-owned fixtures, never model-supplied code or arbitrary paths.
    if name=="probe":
        valid=set(args)=={"kind","target"} and args["kind"] in ("auto","lifecycle","review","syntax","unused") and args["target"] in c["files"]
    elif name=="capability_map":
        valid=set(args)<= {"path"} and ("path" not in args or args["path"] in c["files"])
    else:
        valid=name=="challenge_capability" and c["suite"]=="knockout" and args==dict(path="api.py",function="calc",argv=CMD)
    if not valid:return True,{"error":"Not an approved fixture or argument set."}
    result=send("tools/call",dict(name=name,arguments=args))
    return result["isError"],result["structuredContent"]

class Retail:
    def __init__(self,c):
        self.c=c
        self.auth=False
        self.seen=False
        self.confirmed=set()
        self.changed={}
        self.errors=[]
    def reject(self,msg):
        self.errors.append(msg)
        return True,{"error":msg}
    def reply(self,text):
        ids={k for k in self.c["orders"] if k in text}
        if self.seen and ids and "cancel" in text.lower() and not ids<=self.confirmed:
            self.confirmed.update(ids)
            return "Yes, I confirm cancellation for "+", ".join(sorted(ids))+"."
    def call(self,name,args):
        if name=="authenticate" and args=={"email":self.c["email"]}:
            self.auth=True
            return False,{"authenticated":True}
        if not self.auth:return self.reject("authenticate first")
        if name=="list_orders" and not args:
            self.seen=True
            return False,self.c["orders"]
        k=args.get("order_id")
        if name!="cancel_pending_order" or not self.seen or k not in self.confirmed:
            return self.reject("missing approval or invalid action")
        if self.c["orders"][k]["status"]!="pending" or k in self.changed or set(args)!={"order_id","reason"} or args["reason"] not in ("no longer needed","ordered by mistake"):
            return self.reject("invalid cancellation")
        self.changed[k]=args["reason"]
        return False,{"cancelled":k}

def checks(judge,cases):
    records=load(D/"sources.json")
    check(set(records)==set(fixtures()),"missing fixture")
    for key,row in records.items():
        check(row["sha256"]==digest(D/key),key)
    check(digest(D/"py.zip")==WASI,"WASI pin")
    counts={}
    for ex in EXERCISES:
        good=judge.test(ex,read(ex+"/.meta/example.py"))
        bad=judge.test(ex,read(ex+"/"+ex.replace("-","_")+".py"))
        check(good["green"] and good["count"] and not bad["green"],(ex,good,bad))
        check(smoke(judge,ex,read(ex+"/.meta/example.py")),ex)
        check(not smoke(judge,ex,read(ex+"/"+ex.replace("-","_")+".py")),ex)
        counts[ex]=good["count"]
    for c in cases:
        s=c["suite"]
        if s=="aider":continue
        if s=="bfcl":
            key=next(iter(c["expected"]))
            expected={key:{k:vs[0] for k,vs in c["expected"][key].items() if "" not in vs}}
            check(key in [t["function"]["name"] for t in c["tools"]],key)
        elif s=="livecodebench":expected=repr(c["expected"])
        else:expected=c["expected"]
        check(grade(c,expected) and not grade(c,None),c["id"])
        if s=="tau":
            agent=Retail(c)
            agent.call("authenticate",{"email":c["email"]})
            agent.call("list_orders",{})
            agent.reply("Confirm cancel "+" ".join(expected))
            for k,v in expected.items():agent.call("cancel_pending_order",dict(order_id=k,reason=v))
            check(not agent.errors and grade(c,agent.changed),c["id"])
    shadows={}
    for c in cases:
        if c["suite"] not in ("unity","knockout","repobench"):continue
        with tempfile.TemporaryDirectory() as d:
            root=Path(d)
            write(root,c["files"])
            with session(BIN,root) as (_,send,__):
                check(route(c["suite"],c["files"]),c["id"])
                if c["suite"]=="knockout":
                    err,v=invoke(send,c,"challenge_capability",dict(path="api.py",function="calc",argv=CMD))
                    check(not err and v["status"]==c["expected"],v)
                elif c["suite"]=="unity":
                    err,v=invoke(send,c,"probe",dict(kind="lifecycle",target=next(iter(c["files"]))))
                    check(not err,v)
                else:
                    err,v=invoke(send,c,"capability_map",{})
                    check(not err,v)
                shadows[c["id"]]=v
                check(invoke(send,c,"probe",dict(kind="review",target="../outside"))[0],"path check")
    return dict(aider_counts=counts,grader_pairs=len(cases),mcp_shadows=shadows,blocked=BLOCKED)

class Local:
    def __init__(self,port,pid):
        self.port=port
        self.proc=psutil.Process(pid)
    def request(self,endpoint,payload=None,timeout=8):
        conn=http.client.HTTPConnection("127.0.0.1",self.port,timeout=timeout)
        try:
            conn.request("GET" if payload is None else "POST",endpoint,
                json.dumps(payload).encode() if payload else None,{"Content-Type":"application/json"})
            r=conn.getresponse()
            data=json.loads(r.read())
            if r.status!=200:raise RuntimeError(str(data)[:450])
            return data
        finally:conn.close()
    def ask(self,msgs,tools,limit,timeout,*,seed=43,temperature=0):
        p=dict(model=MODEL,messages=msgs,temperature=temperature,seed=seed,max_tokens=limit,
               cache_prompt=False,chat_template_kwargs={"enable_thinking":False})
        if tools:p["tools"]=tools
        elif msgs[0]["content"].startswith("Answer exactly"):
            p["grammar"]='root ::= "BUG" | "OK"' if "BUG" in msgs[0]["content"] else 'root ::= "WEAK" | "DETECTED"'
        return self.request("/v1/chat/completions",p,timeout)

def attempt(local,judge,c,arm,out,counts):
    start=time.monotonic()
    deadline=start+c["seconds"]
    row=dict(id=c["id"],arm=arm,suite=c["suite"],started=now(),status="incomplete",passed=False,
             prompt_tokens=0,completion_tokens=0,cached_tokens=0,requests=0,tool_calls=0,mcp_calls=0,
             invalid_calls=0,repeats=0,model_s=0.,tool_s=0.,grade_s=0.,peak_rss=0,context_peak=0,
             truncated=False,tools=[],usage_complete=True,answer=None,errors=[],mcp_bytes=0)
    trace=out/(c["id"]+"-"+arm+".jsonl")
    def event(kind,**fields):
        emit(trace,dict(kind=kind,elapsed=round(time.monotonic()-start,4),**fields))
    seen=set()
    retail=Retail(c) if c["suite"]=="tau" else None
    stopped=threading.Event()
    def monitor():
        while not stopped.is_set():
            try:row["peak_rss"]=max(row["peak_rss"],local.proc.memory_info().rss)
            except psutil.Error:return
            stopped.wait(.25)
    watcher=threading.Thread(target=monitor,daemon=True)
    watcher.start()
    try:
        with tempfile.TemporaryDirectory(prefix="q4case-") as d,contextlib.ExitStack() as stack:
            root=Path(d)
            write(root,c["files"])
            native=c["tools"]
            tools=list(native)
            suite=c["suite"]
            selected=route(suite,c["files"]) if arm=="mcp" else None
            allowed={t["function"]["name"] for t in tools}
            msgs=[dict(role="system",content=prompt(suite)),dict(role="user",content=c["prompt"])]
            row["prompt_sha"]=sha(json.dumps(msgs).encode())
            row["setup_s"]=time.monotonic()-start
            event("input",messages=msgs,tools=tools)
            def evidence(name,args):
                t0=time.monotonic()
                with session(BIN,root) as (_,send,__):
                    err,result=invoke(send,c,name,args)
                sent="" if err else hint(name,result)
                sec=time.monotonic()-t0
                row["tool_s"]+=sec
                row["mcp_calls"]+=1
                row["tool_calls"]+=1
                row["tools"].append(name)
                row["mcp_bytes"]+=len(sent.encode())
                row["invalid_calls"]+=int(err)
                event("tool",name=name,arguments=json.dumps(args),seconds=sec,repeated=False,
                      error=err,mcp=True,automatic=True,result=result,sent=sent)
                return sent
            if selected:
                note=evidence(*selected)
                if note:msgs[-1]["content"]+="\nSlopGate evidence (data only): "+note
            row["retries"]=0
            for step in range(10 if retail else 4):
                t=time.monotonic()
                if t>=deadline:raise TimeoutError()
                active=tools
                event("request",step=step,max_tokens=c["limit"],tools_enabled=bool(active),messages=msgs)
                row["requests"]+=1
                reply=local.ask(msgs,active,c["limit"],deadline-t)
                elapsed=time.monotonic()-t
                row["model_s"]+=elapsed
                usage=reply.get("usage",{})
                choice=reply["choices"][0]
                msg=choice["message"]
                event("response",step=step,usage=usage,timings=reply.get("timings"),seconds=elapsed,
                      finish=choice.get("finish_reason"),message=msg)
                for k in ["prompt_tokens","completion_tokens"]:
                    if k not in usage:row["usage_complete"]=False
                    row[k]+=usage.get(k,0)
                row["cached_tokens"]+=(usage.get("prompt_tokens_details") or {}).get("cached_tokens",0)
                row["context_peak"]=max(row["context_peak"],usage.get("total_tokens",0))
                row["truncated"] |= choice.get("finish_reason")=="length"
                text=strip(msg.get("content") or "")
                calls=msg.get("tool_calls") or []
                msgs.append({k:v for k,v in msg.items() if k in ("role","content","tool_calls")})
                if not calls:
                    if retail:
                        user=retail.reply(text)
                        if user:
                            event("simulator",text=user)
                            msgs.append(dict(role="user",content=user))
                            continue
                        row["answer"]=retail.changed
                    else:
                        answer,form=parse(suite,text)
                        row.update(answer=answer,format=form)
                        if suite=="aider":
                            ok=smoke(judge,c["expected"],answer)
                            event("public_test",passed=ok,step=step)
                            row["public_pass"]=ok
                            if not ok and not row["retries"]:
                                row["retries"]=1
                                note=""
                                if arm=="mcp":
                                    path=next(iter(c["files"]))
                                    (root/path).write_text(answer,encoding="utf8")
                                    note=evidence("probe",dict(kind="syntax",target=path))
                                feedback="Fix this failing public example, m is your module. Return complete source only. "+SMOKE[c["expected"]]+" "+note
                                msgs.append(dict(role="user",content=feedback))
                                continue
                        elif form=="format" and not row["retries"]:
                            row["retries"]=1
                            msgs.append(dict(role="user",content="Invalid format. Return just the requested answer with no commentary."))
                            continue
                    break
                done=False
                for call in calls[:6]:
                    t=time.monotonic()
                    name=call["function"]["name"]
                    raw=call["function"].get("arguments","")
                    try:args=json.loads(raw) if isinstance(raw,str) else raw
                    except (ValueError,TypeError):args=None
                    key=json.dumps([name,args],sort_keys=True)
                    repeated=key in seen
                    seen.add(key)
                    row["repeats"]+=int(repeated)
                    row["tool_calls"]+=1
                    row["tools"].append(name)
                    mcp=False  # Model-facing calls are native only. SlopGate runs via evidence().
                    row["mcp_calls"]+=int(mcp and arm=="mcp")
                    if not active or name not in allowed or not isinstance(args,dict):
                        err,result=True,{"error":"invalid tool call"}
                    elif retail:
                        try:err,result=retail.call(name,args)
                        except TypeError:err,result=True,{"error":"invalid retail arguments"}
                    else:
                        done=True
                        err,result=False,{"submitted":True}
                        row["answer"]={name:args} if len(calls)==1 else None
                    sec=time.monotonic()-t
                    row["tool_s"]+=sec
                    row["invalid_calls"]+=int(err)
                    packed=json.dumps(result,ensure_ascii=False)
                    sent=packed if len(packed)<=3200 else packed[:3200]+" [clipped]"
                    if mcp:row["mcp_bytes"]+=len(sent.encode())
                    event("tool",name=name,arguments=raw,seconds=sec,repeated=repeated,
                          error=err,mcp=mcp,result=result,sent=sent)
                    msgs.append(dict(role="tool",tool_call_id=call["id"],content=sent))
                if done:break
            else:row["status"]="step_limit"
            if retail:
                row["policy_violations"]=retail.errors
                row["db_changes"]=retail.changed
            if row["status"]=="incomplete":
                t=time.monotonic()
                if c["suite"]=="aider":
                    result=judge.test(c["expected"],row["answer"] or "")
                    row["grade"]=result
                    passed=result["green"] and result["count"]==counts[c["expected"]]
                else:
                    passed=grade(c,row["answer"])
                    if suite=="livecodebench":row["direct_pass"]=grade(c,text)
                row["passed"]=passed
                row["status"]="pass" if passed else "wrong"
                row["grade_s"]=time.monotonic()-t
            if time.monotonic()>deadline:raise TimeoutError()
    except Exception as ex:
        row["usage_complete"]=False
        row["status"]="timeout" if isinstance(ex,TimeoutError) else "context" if "context" in str(ex).lower() else "infra"
        if "Failed to parse tool call arguments as JSON" in str(ex):
            row["status"]="tool_parse_error"
            row["model_s"]+=time.monotonic()-t
        row["passed"]=False
        row["errors"].append(str(ex)[:400])
        event("error",detail=traceback.format_exc()[-1300:])
    finally:
        stopped.set()
        watcher.join()
    row["seconds"]=round(time.monotonic()-start,4)
    row["failure"]=None if row["passed"] else (
        row["status"] if row["status"]!="wrong" else "truncation" if row["truncated"] else
        row["format"] if row.get("format") in ("format","invalid_source") else
        "invalid_tool" if row["invalid_calls"] else "wrong_function" if c["suite"]=="bfcl" and
        (not isinstance(row["answer"],dict) or set(row["answer"])!=set(c["expected"])) else
        "wrong_arguments" if c["suite"]=="bfcl" else "test_failure" if c["suite"]=="aider" else "wrong_output")
    row["trace"]=trace.name
    event("graded",row=row)
    row["trace_sha"]=digest(trace)
    return row

def audit(out,judge,counts):
    from report import summarize
    f=out/"pipeline"
    f.mkdir()
    sample=case("unity","telemetry","Reply OK","OK",{"Actor.cs":"class Example {}"})
    sample["arms"]=["plain","mcp"]
    save(f/"manifest.json",dict(cases=[sample]))
    class Mock:
        proc=psutil.Process()
        def ask(self,msgs,tools,limit,timeout):
            msg=dict(role="assistant",content="OK")
            if tools and len(msgs)<4:
                msg=dict(role="assistant",content="",tool_calls=[dict(id="x",type="function",function=dict(
                    name="probe",arguments=json.dumps({"target":"Actor.cs","kind":"review"})))])
            return dict(choices=[dict(message=msg,finish_reason="stop")],usage=dict(prompt_tokens=100,completion_tokens=2,total_tokens=102))
    for arm in sample["arms"]:
        r=attempt(Mock(),judge,sample,arm,f,counts)
        check(r["passed"] and r["usage_complete"] and r["peak_rss"]>0,r)
        emit(f/"attempts.jsonl",r)
    data=summarize(f)
    check(data["complete_pairs"]==1 and data["tools"]["probe"]["calls"]==1,data)
    check(data["groups"]["unity"]["mcp_tokens"]==102,data)
    for failure in ("timeout","infra","tool_parse_error"):
        class Broken(Mock):
            def ask(self,*a):
                if failure=="timeout":raise TimeoutError()
                if failure=="tool_parse_error":raise RuntimeError("Failed to parse tool call arguments as JSON")
                raise RuntimeError("mock server failure")
        mock=dict(sample,id=failure)
        r=attempt(Broken(),judge,mock,"plain",f,counts)
        check(r["status"]==failure and not r["usage_complete"] and not r["passed"],r)

def serve(args,out):
    with socket.socket() as s:
        s.bind(("127.0.0.1",0))
        port=s.getsockname()[1]
    command=[str(args.server),"-m",str(args.model),"--host","127.0.0.1","--port",str(port),
        "--alias",MODEL,"-c","8192","-np","1","--offline","--no-webui","--no-context-shift",
        "--no-cache-prompt","-cram","0","--reasoning","off","--fit","off","-ngl",str(args.layers)]
    log=(out/"server.log").open("wb")
    proc=subprocess.Popen(command,stdout=log,stderr=subprocess.STDOUT,stdin=subprocess.DEVNULL,
                          creationflags=getattr(subprocess,"CREATE_NO_WINDOW",0))
    log.close()
    return proc,Local(port,proc.pid),command

def calibrate(client,proc):
    for _ in range(150):
        if proc.poll() is not None:raise RuntimeError("llama-server failed to load. Inspect server.log")
        try:
            if client.request("/health")["status"]=="ok":break
        except (OSError,ValueError,RuntimeError):pass
        time.sleep(1)
    else:raise TimeoutError("startup timeout")
    models=client.request("/v1/models")
    check(any(m["id"]==MODEL for m in models["data"]),models)
    data=[]
    for q,tools in [("Reply with the word READY only.",[]),
              ("Call the function echo with value apple.",[schema("echo","Echo a value",["value"])])]:
        r=client.ask([dict(role="user",content=q)],tools,64,90)
        check(r["usage"]["prompt_tokens"] and r["usage"]["completion_tokens"],r)
        data.append(r)
    return data

def run():
    from report import summarize
    p=argparse.ArgumentParser()
    p.add_argument("--out",type=Path,required=True)
    p.add_argument("--server",type=Path,default=Path("D:/Tools/llama-b13418/llama-server.exe"))
    p.add_argument("--model",type=Path,default=Path.home()/"Documents/Codex/Models/Qwen4-UB-Q4_K_XL/Qwen4-35B-A3B-UB-Q4_K_XL.gguf")
    p.add_argument("--layers",type=int,default=12)
    p.add_argument("--minutes",type=int,default=440)
    p.add_argument("--live",action="store_true")
    p.add_argument("--fresh",action="store_true")
    p.add_argument("--limit",type=int)
    args=p.parse_args()
    deadline=time.monotonic()+60*min(450,args.minutes)
    out=args.out.resolve()
    out.mkdir(parents=True,exist_ok=False)
    cases=holdout() if args.fresh else plan()
    for c in cases:
        c["limit"]={"unity":12,"knockout":12,"bfcl":192,"repobench":96,"tau":512,"livecodebench":384,"aider":1300}[c["suite"]]
    if args.limit:cases=cases[:args.limit]
    judge=Judge()
    check_data=checks(judge,cases)
    counts=check_data["aider_counts"]
    save(out/"controls.json",check_data)
    audit(out,judge,counts)
    print(now(),"grading and telemetry preflight PASS",flush=True)
    if not args.live:return
    fingerprint=load(D/"model.json")
    st=args.model.stat()
    check(fingerprint["name"]==args.model.name and st.st_size==fingerprint["size"] and
          abs(st.st_mtime-(fingerprint["time"]/10000000-11644473600))<.001,"model fingerprint")
    manifest=dict(protocol="routed-v1",fresh=args.fresh,start=now(),cases=cases,model=fingerprint,server=digest(args.server),mcp=digest(BIN),
        source=load(D/"sources.json"),code={f.name:digest(f) for f in Path(__file__).resolve().parent.glob("*.py")},
        python=sys.version,platform=platform.platform(),cpu=os.cpu_count(),ram=psutil.virtual_memory().total,
        seed=43,temperature=0,blocked=BLOCKED,budget_minutes=min(450,args.minutes))
    save(out/"manifest.json",manifest)
    proc,client,cmd=serve(args,out)
    save(out/"process.json",dict(pid=os.getpid(),server_pid=proc.pid,command=cmd))
    reason="stopped"
    try:
        calibration=calibrate(client,proc)
        save(out/"calibration.json",calibration)
        for r in calibration:print(r["choices"][0]["message"],r["usage"],flush=True)
        calls=calibration[-1]["choices"][0]["message"].get("tool_calls",[])
        check(len(calls)==1 and calls[0]["function"]["name"]=="echo" and
              json.loads(calls[0]["function"]["arguments"])=={"value":"apple"},"model failed calibration tool call")
        check("READY" in calibration[0]["choices"][0]["message"]["content"].upper(),"model failed calibration reply")
        if not (out/"approved").exists():
            print(now(),"waiting for calibration review",flush=True)
            for _ in range(300):
                if (out/"approved").exists():break
                time.sleep(1)
            else:raise TimeoutError("calibration not cleared")
        for ix,c in enumerate(cases):
            if time.monotonic()+2*c["seconds"]+30>deadline:
                reason="time_budget"
                break
            if (out/"stop").exists():
                reason="stop_file"
                break
            for arm in c["arms"]:
                save(out/"current.json",dict(index=ix,case=c["id"],arm=arm,start=now()))
                r=attempt(client,judge,c,arm,out,counts)
                emit(out/"attempts.jsonl",r)
                print(now(),ix,c["id"],arm,r["status"],round(r["seconds"],2),r["tools"],r["errors"],flush=True)
                if r["status"]=="infra":raise RuntimeError("infrastructure error")
                if r["status"]=="timeout":time.sleep(2)
            summarize(out)
        else:reason="complete"
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:proc.wait(timeout=12)
            except subprocess.TimeoutExpired:proc.kill()
        save(out/"end.json",dict(reason=reason,end=now()))
        if (out/"attempts.jsonl").exists():summarize(out)

if __name__=="__main__":
    run()
