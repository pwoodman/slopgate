"""Compare aligned runs and audit format effects using the frozen direct-answer grader."""
import argparse
from collections import Counter
from pathlib import Path
import json
from cases import grade
from routing import parse


def collect(folder):
    manifest=json.loads((folder/"manifest.json").read_bytes())
    cases={c["id"]:c for c in manifest["cases"]}
    totals={"plain":Counter(),"mcp":Counter()}
    rowset={}
    for r in map(json.loads,(folder/"attempts.jsonl").read_bytes().splitlines()):
        key=r["id"],r["arm"]
        if key in rowset or r["status"]=="infra" or not r["usage_complete"]:
            raise ValueError(f"Incomplete or repeated attempt {key}")
        rowset[key]=r
        b=totals[r["arm"]]
        b.update(n=1,passed=int(r["passed"]),tokens=r["prompt_tokens"]+r["completion_tokens"],
                 seconds=r["seconds"],requests=r["requests"],calls=r["mcp_calls"],
                 routed=int(bool(r["mcp_calls"])),retries=r.get("retries",0),
                 truncated=int(r["truncated"]))
        b["direct"]+=int(r.get("direct_pass",r["passed"]))
        events=list(map(json.loads,(folder/r["trace"]).read_bytes().splitlines()))
        for e in events:
            if e["kind"]=="tool" and e["mcp"]:
                b["tool_errors"]+=int(e["error"])
        if r["suite"]=="livecodebench":
            c=cases[r["id"]]
            msg=next((e["message"]["content"] for e in reversed(events) if e["kind"]=="response"),"") or ""
            clean=msg.strip()
            if clean.startswith("```") and clean.endswith("```"):clean=clean.partition("\n")[2][:-3].strip()
            value,form=parse(r["suite"],clean)
            b["literal_format"]+=int(form=="format")
            b["literal_wrong"]+=int(form!="format" and not grade(c,value))
            b["literal_correct"]+=int(grade(c,value))
            b["literal_direct"]+=int(grade(c,clean))
            b["literal_last_line"]+=int(bool(clean) and grade(c,clean.splitlines()[-1].strip()))
    if len(rowset)!=2*len(cases):raise ValueError("Missing pair")
    discordant=Counter()
    for name in cases:
        a=rowset[name,"plain"]
        b=rowset[name,"mcp"]
        if a["prompt_sha"]!=b["prompt_sha"]:raise ValueError(name)
        if a["passed"]!=b["passed"]:
            discordant["wins" if b["passed"] else "losses"]+=1
    return manifest,dict(arms=totals,paired=discordant)


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("run",type=Path)
    parser.add_argument("--baseline",type=Path)
    args=parser.parse_args()
    manifest,report=collect(args.run)
    if args.baseline:
        old,stats=collect(args.baseline)
        for key in ("model","server","temperature","seed"):
            if old[key]!=manifest[key]:raise ValueError("Different "+key)
        for c,d in zip(old["cases"],manifest["cases"],strict=True):
            for k in ("id","prompt","expected","files","tools","arms"):
                if c[k]!=d[k]:raise ValueError(f"Unmatched {k} in {c['id']}")
        report["previous"]=stats
    print(json.dumps(report,indent=2))
