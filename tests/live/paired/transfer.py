"""A diagnostic study of previously unused exercises. Never run candidate Python on the host."""
import argparse, json, tempfile, time, subprocess
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from sources import AIDER, RAW, fetch
from repair import partition
from trial import BIN,D,Judge,emit,now,save,load,check,digest,session,write,serve,calibrate,strip

EXERCISES=("robot-name","simple-linked-list","tree-building","poker","zipper","bowling")
def download(ex):
    stem=ex.replace("-","_")
    base=RAW+"Aider-AI/polyglot-benchmark/"+AIDER+"/python/exercises/practice/"+ex+"/"
    return dict(fetch(("transfer/"+ex+"/"+file,base+file)) for file in
                [stem+".py",stem+"_test.py",".docs/instructions.md",".meta/example.py"])

def setup(j,ex):
    stem=ex.replace("-","_")
    folder=D/"transfer"/ex
    def read(name):return (folder/name).read_text(encoding="utf8")
    stub=read(stem+".py")
    full=read(stem+"_test.py")
    nodes,public,held=partition(full)
    sources=[public,held,full]
    counts=[]
    for text in sources:
        ref=j.test(ex,read(".meta/example.py"),text.encode())
        check(ref["green"],(ex,ref))
        counts.append(ref["count"])
    check(counts[0]+counts[1]==counts[2] and min(counts)>0,counts)
    check(not j.test(ex,stub,full.encode())["green"],"stub passes")
    return dict(ex=ex,stub=stub,docs=read(".docs/instructions.md"),public=public,
                held=held,full=full,counts=counts)

def visible(j,t,answer):
    result=j.test(t["ex"],answer,t["public"].encode())
    return result["green"] and result["count"]==t["counts"][0],result["tail"]

def context(stem,source,public):
    # Supply only code provided to both arms. No solution or held-out file in this directory.
    with tempfile.TemporaryDirectory() as tmp:
        root=Path(tmp)
        write(root,{stem+".py":source,"test_api.py":public})
        with session(BIN,root) as (call,_,__):
            page=call("inspect",path=stem+".py",also=["test_api.py"])
            return page.get("call_sites",[])

def advice(tail):
    with tempfile.TemporaryDirectory() as tmp,session(BIN,Path(tmp)) as (call,_,__):
        return call("probe",kind="diagnose",target=tail)

def attempt(t,j,client,arm,out):
    ex=t["ex"]
    stem=ex.replace("-","_")
    start=time.monotonic()
    events=[]
    pub=t["public"][:1600]
    source=t["stub"]
    common=("Implement "+stem+".py in standard Python. Keep the public API. Generalize beyond examples."
            "\nSpecification\n"+t["docs"]+"\nStarter\n"+source+"\nPublic test excerpt\n"+pub)
    messages=[dict(role="system",content="Return one complete runnable Python file only. No explanations."),
              dict(role="user",content=common)]
    if arm=="mcp":
        sites=context(stem,source,pub)
        events.append(dict(tool="inspect",sites=sites))
        if sites:messages[-1]["content"]+="\nStatic caller evidence:\n"+"\n".join(sites)
    for step in range(2):
        reply=client.ask(messages,[],1800,380)
        events.append(dict(request=list(messages),response=reply))
        message=reply["choices"][0]["message"]
        source=strip(message["content"] or "")
        ok,tail=visible(j,t,source)
        events.append(dict(public_pass=ok,tail=tail))
        if ok or step:break
        retry="Correct the failure below without changing the interface. Return only the entire source.\n"+tail
        if arm=="mcp":
            detail=advice(tail)
            events.append(dict(tool="diagnose",diagnosis=detail))
            if detail["kind"]!="unknown":retry+="\nDiagnostic: "+detail["next"]
        messages.extend([message,dict(role="user",content=retry)])
    return dict(ex=ex,arm=arm,events=events,source=source,public_pass=ok,seconds=time.monotonic()-start,
                tokens=sum(e["response"]["usage"]["total_tokens"] for e in events if "response" in e))

def main():
    p=argparse.ArgumentParser()
    p.add_argument("out",type=Path)
    p.add_argument("--live",action="store_true")
    p.add_argument("--grade-only",action="store_true")
    p.add_argument("--server",type=Path,default=Path("D:/Tools/llama-b13418/llama-server.exe"))
    p.add_argument("--model",type=Path,default=Path.home()/"Documents/Codex/Models/Qwen4-UB-Q4_K_XL/Qwen4-35B-A3B-UB-Q4_K_XL.gguf")
    p.add_argument("--layers",type=int,default=12)
    args=p.parse_args()
    out=args.out.resolve()
    if args.grade_only:
        check(not args.live and not (out/"end.json").exists(),"choose an unfinished study")
        return grade_saved(out,Judge())
    out.mkdir(exist_ok=False)
    with ThreadPoolExecutor(4) as pool:records=list(pool.map(download,EXERCISES))
    j=Judge()
    tasks=[]
    for ex in EXERCISES:
        t=setup(j,ex)
        tasks.append(t)
        print("reference",ex,t["counts"],flush=True)
    if not args.live:return
    model=load(D/"model.json")
    check(args.model.stat().st_size==model["size"] and digest(args.model).lower()==model["hash"].lower(),"model changed")
    save(out/"manifest.json",dict(tasks=tasks,start=now(),model=model,binary=digest(BIN),server=digest(args.server),
         source=records,code={n:digest(Path(__file__).with_name(n)) for n in ("trial.py","transfer.py","sandbox.py","repair.py","sources.py")}))
    import evidence_cases
    evidence=evidence_cases.collect()
    save(out/'evidence-cases.json',dict(cases=evidence,script=digest(Path(evidence_cases.__file__))))
    proc,client,cmd=serve(args,out)
    try:
        a,b=calibrate(client,proc)
        check(a["choices"][0]["message"]["content"].strip()=="READY","calibration")
        f=b["choices"][0]["message"]["tool_calls"][0]["function"]
        check(f["name"]=="echo" and json.loads(f["arguments"])=={"value":"apple"},"function")
        evidence_cases.measure(client,evidence,out)
        for i,t in enumerate(tasks):
            for arm in (["mcp","plain"] if i%2 else ["plain","mcp"]):
                r=attempt(t,j,client,arm,out)
                emit(out/"attempts.jsonl",r)
                print(r["ex"],arm,r["public_pass"],r["tokens"],flush=True)
    finally:
        proc.terminate()
        try:proc.wait(10)
        except subprocess.TimeoutExpired:proc.kill()
    grade_saved(out,j)

def grade_saved(out,j):
    # Only grade after both arms have committed all submissions.
    tasks=load(out/"manifest.json")["tasks"]
    attempts=out/"attempts.jsonl"
    frozen=digest(attempts)
    rows=list(map(json.loads,attempts.read_bytes().splitlines()))
    check(len(rows)==len(tasks)*2 and {(r["ex"],r["arm"]) for r in rows}==
          {(t["ex"],arm) for t in tasks for arm in ("plain","mcp")},"incomplete submissions")
    tmp=out/"grades.partial"
    tmp.write_bytes(b"")
    for r in rows:
        r["submitted"]=r.pop("utc")
        t=next(t for t in tasks if t["ex"]==r["ex"])
        for k,count in zip(("held","full"),t["counts"][1:]):
            result=j.test(t["ex"],r["source"],t[k].encode())
            r[k]=result
            r[k+"_pass"]=result["green"] and result["count"]==count
        emit(tmp,r)
    check(digest(attempts)==frozen,"submissions changed")
    tmp.replace(out/"grades.jsonl")
    save(out/"end.json",dict(end=now(),digest=digest(out/"grades.jsonl"),submissions=frozen,grader=digest(Path(__file__))))

if __name__=="__main__":main()
