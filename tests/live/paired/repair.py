"""Matched second-stage repair. Only alternate test methods are made public."""
import argparse, ast, json, tempfile, time, subprocess
from pathlib import Path
from trial import (BIN, D, ROOT, EXERCISES, Judge, digest, now, save, load, emit, check, session,
                   write, serve, calibrate, sha)


def partition(source):
    nodes=[n for cls in ast.parse(source).body if isinstance(cls,ast.ClassDef)
           for n in cls.body if isinstance(n,ast.FunctionDef) and n.name.startswith("test_")]
    check(len(nodes)>=2,"No holdout methods")
    lines=source.splitlines(keepends=True)
    def part(parity):
        rows=lines[:]
        for n in nodes[parity::2]:
            start=min([n.lineno]+[x.lineno for x in n.decorator_list])-1
            rows[start:n.end_lineno]=["\n"]*(n.end_lineno-start)
        text="".join(rows)
        ast.parse(text)
        return text
    return nodes[::2],part(1),part(0)


def inspect_public(public,nodes,failures):
    excerpts=[]
    with tempfile.TemporaryDirectory() as temp:
        root=Path(temp)
        write(root,{"public_test.py":public})
        with session(BIN,root) as (_,send,__):
            ranked=sorted(nodes,key=lambda n:(n.name not in failures,n.lineno))
            for node in ranked[:3]:
                args=dict(path="public_test.py",start=node.lineno,end=min(node.end_lineno,node.lineno+14))
                r=send("tools/call",dict(name="inspect",arguments=args))
                check(not r["isError"],r)
                text=r["structuredContent"]["text"]
                check(text.strip()=="\n".join(public.splitlines()[args["start"]-1:args["end"]]).strip(),"wrong span")
                excerpts.append(dict(arguments=args,text=text))
    return excerpts


def prepare(j,base,ex):
    stem=ex.replace("-","_")
    case=next(c for c in base["cases"] if c["id"]=="aider-"+ex)
    parent=Path(base["parent"])
    rows=[r for r in map(json.loads,(parent/"attempts.jsonl").read_bytes().splitlines()) if r["id"]==case["id"]]
    check(len(rows)==2 and rows[0]["answer"]==rows[1]["answer"],"different starting implementations")
    for r in rows:check(digest(parent/r["trace"])==r["trace_sha"],"changed trace")
    candidate=rows[0]["answer"]
    test=D/ex/(stem+"_test.py")
    check(digest(test)==base["source"][ex+"/"+test.name]["sha256"],"test changed")
    nodes,public,hidden=partition(test.read_text(encoding="utf8"))
    ref=(D/ex/".meta/example.py").read_text(encoding="utf8")
    counts=[]
    for part in [public.encode(),hidden.encode(),None]:
        result=j.test(ex,ref,part)
        check(result["green"],(ex,result))
        counts.append(result["count"])
    check(counts[0]+counts[1]==counts[2] and counts[0]==len(nodes),(ex,counts))
    initial=j.test(ex,candidate,public.encode())
    failures=[n.name for n in nodes if n.name in initial["tail"]]
    eligible=not (initial["green"] and initial["count"]==counts[0])
    spans=inspect_public(public,nodes,failures) if eligible else []
    return dict(ex=ex,counts=counts,eligible=eligible,parent=str(parent),candidate=candidate,
                prompt=case["prompt"],initial=initial,failures=failures,spans=spans,public=public,hidden=hidden)


def fix(client,j,task,arm,out):
    start=time.monotonic()
    ex=task["ex"]
    answer=task["candidate"]
    row=dict(ex=ex,arm=arm,eligible=task["eligible"],input_tokens=0,output_tokens=0)
    if task["eligible"]:
        evidence=""
        if arm=="mcp":
            t=time.monotonic()
            selected=inspect_public(task["public"],
                        [n for n in ast.walk(ast.parse(task["public"])) if isinstance(n,ast.FunctionDef) and n.name.startswith("test_")],
                        task["failures"])
            check(selected==task["spans"],"public inspection changed")
            row["calls"]=len(selected)
            row["inspection_s"]=time.monotonic()-t
            evidence="\nPublic callers:\n"+"".join(n["text"] for n in selected)[:1200]
        question=(task["prompt"]+"\nPrevious submission:\n"+answer+"\nPublic test failure:\n"+
                  task["initial"]["tail"][-530:]+evidence+
                  "\nFix the underlying defect, including edge cases. Preserve the API. Return the complete corrected file.")
        messages=[dict(role="system",content="Write only Python source. No explanations or fences."),
                  dict(role="user",content=question)]
        r=client.ask(messages,[],1500,320)
        row.update(messages=messages,response=r,input_tokens=r["usage"]["prompt_tokens"],
                   output_tokens=r["usage"]["completion_tokens"])
        from trial import strip
        answer=strip(r["choices"][0]["message"]["content"])
    row["answer"]=answer
    for k,part,count in zip(["public","hidden","full"],[task["public"].encode(),task["hidden"].encode(),None],task["counts"]):
        result=j.test(ex,answer,part)
        row[k]=result
        row[k+"_pass"]=result["green"] and result["count"]==count
    row["seconds"]=time.monotonic()-start
    emit(out/"repairs.jsonl",row)
    print(ex,arm,row["eligible"],row["public_pass"],row["hidden_pass"],row["full_pass"],flush=True)


def main():
    p=argparse.ArgumentParser()
    p.add_argument("out",type=Path)
    p.add_argument("--original",type=Path,default=D/"replay1")
    p.add_argument("--fresh",type=Path,default=D/"routed2")
    p.add_argument("--live",action="store_true")
    args=p.parse_args()
    out=args.out.resolve()
    out.mkdir(exist_ok=False)
    j=Judge()
    tasks=[]
    for parent in (args.original,args.fresh):
        base=load(parent/"manifest.json")
        check(base["mcp"]==digest(BIN) and base["model"]==load(D/"model.json"),"changed runtime")
        base["parent"]=str(parent)
        for c in base["cases"]:
            if c["suite"]=="aider":
                tasks.append(prepare(j,base,c["expected"]))
    check(len(tasks)==len(EXERCISES),"missing exercises")
    cmd=load(args.original/"process.json")["command"]
    args.server=Path(cmd[0])
    args.model=Path(cmd[cmd.index("-m")+1])
    args.layers=int(cmd[cmd.index("-ngl")+1])
    check(base["server"]==digest(args.server),"different server")
    save(out/"study.json",dict(start=now(),tasks=tasks,model=base["model"],binary=digest(BIN),script=digest(Path(__file__))))
    print("preflight",[(t["ex"],t["eligible"]) for t in tasks],flush=True)
    if not args.live:return
    proc,client,cmd=serve(args,out)
    try:
        a,b=calibrate(client,proc)
        check(a["choices"][0]["message"]["content"].strip()=="READY","calibration")
        f=b["choices"][0]["message"]["tool_calls"][0]["function"]
        check(f["name"]=="echo" and json.loads(f["arguments"])=={"value":"apple"},"function")
        for i,t in enumerate(tasks):
            for arm in (["plain","mcp"] if i%2==0 else ["mcp","plain"]):
                fix(client,j,t,arm,out)
        save(out/"end.json",dict(end=now(),digest=digest(out/"repairs.jsonl")))
    finally:
        proc.terminate()
        try:proc.wait(10)
        except subprocess.TimeoutExpired:proc.kill()

if __name__=="__main__":main()
