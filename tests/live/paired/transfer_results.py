"""Check the separation of grading and generation, then summarize paired cases."""
from collections import Counter
import json,sys
from pathlib import Path
from hashlib import sha256

def check(ok):
    if not ok:raise ValueError("Incomplete or inconsistent trial")

def collect(d):
    def lines(name):return list(map(json.loads,(d/name).read_bytes().splitlines()))
    manifest=json.loads((d/"manifest.json").read_bytes())
    tasks={t["ex"]:t for t in manifest["tasks"]}
    attempts=lines("attempts.jsonl")
    graded=lines("grades.jsonl")
    digest=json.loads((d/"end.json").read_bytes())["digest"]
    check(digest==sha256((d/"grades.jsonl").read_bytes()).hexdigest())
    check(len(graded)==len(attempts)==2*len(tasks))
    check(attempts[-1]["utc"]<graded[0]["utc"])
    seen=set()
    arms={"plain":Counter(),"mcp":Counter()}
    report=[]
    for r,g in zip(attempts,graded,strict=True):
        check(g["submitted"]==r["utc"] and all(g[k]==v for k,v in r.items() if k!="utc"))
        ex=r["ex"]
        key=(ex,r["arm"])
        check(key not in seen)
        seen.add(key)
        b=arms[r["arm"]]
        task=tasks[ex]
        check(task["counts"][0]+task["counts"][1]==task["counts"][2])
        events=r["events"]
        model=[e for e in events if "response" in e]
        check(len(model) in (1,2))
        check(r["tokens"]==sum(e["response"]["usage"]["prompt_tokens"]+e["response"]["usage"]["completion_tokens"] for e in model))
        for field,n in zip(("held","full"),task["counts"][1:]):
            check(g[field+"_pass"]==(g[field]["green"] and g[field]["count"]==n))
        stats=dict(public=int(r["public_pass"]),hidden=int(g["held_pass"]),all_pass=int(g["full_pass"]),
                   retries=len(model)-1,tokens=r["tokens"],seconds=round(r["seconds"],2),
                   with_links=int(any(e.get("sites") for e in events)),
                   diagnosed=int(any(e.get("diagnosis",{}).get("kind","unknown")!="unknown" for e in events)),
                   clipped=sum(e["response"]["choices"][0]["finish_reason"]=="length" for e in model))
        b.update(stats)
        report.append(dict(ex=ex,arm=r["arm"],**stats))
    codes=json.loads((d/"evidence-cases.json").read_bytes())["cases"]
    seen=set()
    adherence={"status":Counter(),"observation":Counter()}
    for e in lines("evidence.jsonl"):
        i=e["index"]
        mode=e["mode"]
        check((i,mode) not in seen)
        seen.add((i,mode))
        case=codes[i]
        check(case["report"]["observed"]["tests_failed_with_knockout"]==case["detected"])
        check(e["passed"]==(e["answer"]==e["expected"]))
        b=adherence[mode]
        b.update(cases=1,correct=int(e["passed"]),malformed=int(e["answer"] not in ("YES","NO")),
                 tokens=e["response"]["usage"]["total_tokens"])
    check(len(seen)==2*len(codes))
    result=dict(arms=arms,adherence=adherence,cases=report)
    (d/"results.json").write_text(json.dumps(result,indent=2))
    return result

if __name__=="__main__":
    data=collect(Path(sys.argv[1]))
    print(data["arms"],data["adherence"])
