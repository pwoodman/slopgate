"""Read immutable traces and publish a continuously updated local diagnostic report."""
import sys
from sources import D
sys.path.insert(0,str(D/"deps"))
import psutil
import argparse, hashlib, json, time, os
from collections import Counter, defaultdict
from pathlib import Path
from report import load

def render(d):
    manifest=load(d/"manifest.json")
    controls=load(d/"controls.json")["mcp_shadows"]
    cases={c["id"]:c for c in manifest["cases"]}
    grouped=defaultdict(dict)
    tools=defaultdict(Counter)
    audit=[]
    for line in (d/"attempts.jsonl").read_bytes().splitlines(keepends=True):
        if not line.endswith(b"\n"):continue
        r=json.loads(line)
        name=r["id"]
        arm=r["arm"]
        raw=(d/r["trace"]).read_bytes()
        if hashlib.sha256(raw).hexdigest()!=r["trace_sha"] or arm in grouped[name]:
            raise ValueError("Trace mismatch or duplicate "+name)
        events=list(map(json.loads,raw.splitlines()))
        if events[-1]["row"]!={k:v for k,v in r.items() if k not in ("utc","trace_sha")}:
            raise ValueError("Grade mismatch "+name)
        grouped[name][arm]=r
        r["events"]=events
    rows=defaultdict(Counter)
    failures=Counter()
    order=defaultdict(Counter)
    total=Counter()
    for name,c in cases.items():
        bucket=rows[c["suite"]]
        bucket["plan"]+=1
        if len(grouped[name])!=2:continue
        x,y=grouped[name]["plain"],grouped[name]["mcp"]
        if x["prompt_sha"]!=y["prompt_sha"] or x["events"][0]["messages"]!=y["events"][0]["messages"]:
            raise ValueError("Unequal input "+name)
        if "infra" in (x["status"],y["status"]):
            total["infra"]+=1
            continue
        win=int(y["passed"])-int(x["passed"])
        delta={1:"win",-1:"loss",0:"tie"}[win]
        order[c["arms"][0]][delta]+=1
        bucket.update(n=1,plain=int(x["passed"]),mcp=int(y["passed"]),used=int(bool(y["mcp_calls"])),
                      wins=int(win==1),losses=int(win==-1),extra=y["seconds"]-x["seconds"])
        total["pairs"]+=1
        if x["usage_complete"] and y["usage_complete"]:
            bucket["metered"]+=1
            for r in (x,y):
                bucket[r["arm"]+"_tokens"]+=r["prompt_tokens"]+r["completion_tokens"]
        else:total["unmetered"]+=1
        calls=[]
        for r in (x,y):
            if r["failure"]:failures[r["arm"]+" "+r["failure"]]+=1
            total["truncated"]+=int(r["truncated"])
            total["policy"]+=len(r.get("policy_violations",[]))
            for e in r["events"]:
                if e["kind"]!="tool" or not e["mcp"]:continue
                tool=e["name"]
                if tool=="probe":
                    try:kind=json.loads(e["arguments"]).get("kind")
                    except (TypeError,ValueError,AttributeError):kind=None
                    tool+="."+str(kind if kind in ("auto","review","syntax","lifecycle","unused") else "other")
                calls.append(tool)
                tools[tool].update(calls=1,errors=int(e["error"]),repeats=int(e["repeated"]),
                                   clipped=int(e["sent"].endswith(" [clipped]")),seconds=e["seconds"],
                                   size=len(e["sent"].encode()))
        for tool in set(calls):tools[tool][delta]+=1
        note=""
        if c["suite"]=="unity":
            hit=controls[name]["total"]>0
            correct=hit==(c["expected"]=="BUG")
            total["shadow"]+=int(correct)
            if not y["passed"] and correct:
                note="Lifecycle control matched label"
        if win or not y["passed"] or y["invalid_calls"] or y["repeats"] or y["truncated"]:
            audit.append(f'| {name} | {delta} | [{x["status"]}]({x["trace"]}) | [{y["status"]}]({y["trace"]}) | {", ".join(calls) or "-"} | {y["invalid_calls"]} | {y["repeats"]} | {note} |')
    end=load(d/"end.json") if (d/"end.json").exists() else {}
    lines=["# Qwen4 paired pilot", "",
        f'**{end.get("reason","In progress")}** &nbsp; {total["pairs"]} of {len(cases)} valid pairs. Last attempt at {rtime(grouped)}.',
        "", "Each case uses identical base prompts. The routed protocol automatically attaches applicable SlopGate evidence to one arm. These are adapted subsets. Wins and losses count changed outcomes in the MCP arm. A call can be unsuccessful. Token totals exclude pairs with incomplete usage.",
        "", "| Suite | Pairs / planned | Plain pass | MCP pass | Wins | Losses | Used MCP | Plain tokens | MCP tokens | Extra s/pair |",
        "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for s,b in rows.items():
        n=b["n"]
        delta=f'{b["extra"]/n:+.1f}' if n else "-"
        lines.append(f'| {s} | {n}/{b["plan"]} | {b["plain"]} | {b["mcp"]} | {b["wins"]} | {b["losses"]} | {b["used"]} | {b["plain_tokens"]} | {b["mcp_tokens"]} | {delta} |')
    lines.extend(["","## SlopGate calls", "",
        "A pair may use multiple tools. The outcomes below describe associations. Repeats have the same arguments within a trial.",
        "", "| Tool | Calls | Errors | Repeats | Clipped | Bytes sent | Seconds | Pair wins | Pair losses |",
        "|---|---:|---:|---:|---:|---:|---:|---:|---:|"])
    for t,b in sorted(tools.items()):
        lines.append(f'| {t} | {b["calls"]} | {b["errors"]} | {b["repeats"]} | {b["clipped"]} | {b["size"]} | {b["seconds"]:.2f} | {b["win"]} | {b["loss"]} |')
    lines.extend(["","## Checks","",
        f'- {total["infra"]} infrastructure pairs excluded, {total["unmetered"]} pairs without complete usage, {total["truncated"]} truncated attempts, {total["policy"]} retail policy violations.',
        f'- Independent lifecycle finding presence matched {total["shadow"]}/{rows["unity"]["n"]} completed Unity labels. Inspect findings to check their reasoning.',
        "- Failure counts by arm "+json.dumps(failures),
        "- Outcomes by arm run first "+json.dumps(order),
        "- Unscored suites "+", ".join(manifest["blocked"]),
        "", "## Review queue", "",
        "Trace files contain full local data. Check schema selection and rejections first, then compare successful calls with the answer and control. Invalid calls and repeats include native task functions.",
        "", "| Case | Change | Plain | MCP | SlopGate calls | Invalid | Repeats | Note |","|---|---|---|---|---|---:|---:|---|", *audit,
        "", "[Pair data](pairs.csv) / [Summary](summary.json) / [Controls](controls.json)"])
    tmp=d/f"results-{os.getpid()}.tmp"
    tmp.write_text("\n".join(lines)+"\n",encoding="utf8")
    tmp.replace(d/"RESULTS.md")

def rtime(grouped):
    return max((r["utc"] for arms in grouped.values() for r in arms.values()),default="pending")

if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("directory",type=Path)
    p.add_argument("--watch",action="store_true")
    a=p.parse_args()
    while True:
        done=(a.directory/"end.json").exists()
        if (a.directory/"attempts.jsonl").exists():render(a.directory)
        if done or not a.watch:break
        if not psutil.pid_exists(load(a.directory/"process.json")["pid"]):
            raise RuntimeError("Runner exited unexpectedly")
        time.sleep(45)
