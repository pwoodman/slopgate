"""Separate interface and budget failures from model answers without overwriting primary grades."""
import csv, json, time, os, argparse
from collections import Counter,defaultdict
from insights import psutil,load

from pathlib import Path

def review(folder):
    pairs=defaultdict(dict)
    sides=[]
    for line in (folder/"attempts.jsonl").read_bytes().splitlines(keepends=True):
        if not line.endswith(b"\n"):continue
        r=json.loads(line)
        events=list(map(json.loads,(folder/r["trace"]).read_bytes().splitlines()))
        resp=[e for e in events if e["kind"]=="response"]
        tool=[e for e in events if e["kind"]=="tool" and e["mcp"]]
        denied=sum(isinstance(e["result"],dict) and e["result"].get("error")=="Not an approved fixture or argument set." for e in tool)
        success=sum(not e["error"] for e in tool)
        initial=resp[0]["usage"].get("prompt_tokens") if resp and resp[0].get("usage") else None
        issue=[]
        if denied:issue.append("fixture gate")
        if r["truncated"]:issue.append("token cap")
        if r["status"] in ("step_limit","timeout","context","infra"):issue.append(r["status"])
        if not r["usage_complete"]:issue.append("usage missing")
        row=dict(id=r["id"],arm=r["arm"],suite=r["suite"],passed=r["passed"],status=r["status"],
            flags=" / ".join(issue),mcp_attempts=len(tool),mcp_accepted=success,fixture_denials=denied,
            other_mcp_errors=len(tool)-success-denied,first_input=initial,
            later_inputs=r["prompt_tokens"]-initial if initial is not None and r["usage_complete"] else None,
            generated=r["completion_tokens"] if r["usage_complete"] else None,
            seconds=r["seconds"],trace=r["trace"])
        sides.append(row)
        pairs[r["id"]][r["arm"]]=row
    if not sides:return
    groups=defaultdict(Counter)
    for arms in pairs.values():
        if len(arms)!=2:continue
        x,y=arms["plain"],arms["mcp"]
        if "infra" in (x["status"],y["status"]):continue
        b=groups[x["suite"]]
        b.update(n=1,requested=int(y["mcp_attempts"]>0),accepted=int(y["mcp_accepted"]>0),
                 gate=int(y["fixture_denials"]>0),steps=int("step_limit" in (x["status"],y["status"])),
                 capped=int(any("token cap" in r["flags"] for r in arms.values())))
        if x["first_input"] is not None and y["first_input"] is not None:
            b["extra"]+=y["first_input"]-x["first_input"]
            b["metered"]+=1
        if not x["flags"] and not y["flags"]:
            b.update(clean=1,plain=int(x["passed"]),mcp=int(y["passed"]))
    text=["# Diagnostic exclusions", "",
          "Keep the [primary results](RESULTS.md) for the full cost of offering tools. The remaining subset here excludes pairs where either arm hit a token, step, context or time limit, lacked usage, or received a fixture allowlist denial. Filtering after outcomes can bias comparisons. All columns count pairs except mean added input tokens on the initial request. Flags overlap. Accepted means at least one call returned without error.",
          "", "| Suite | Pairs | Requested | Accepted | Gate denied | Token cap | Step cap | Extra prompt tokens | Remaining | Plain pass | MCP pass |",
          "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for s,b in groups.items():
        tokens=round(b["extra"]/b["metered"],1) if b["metered"] else "-"
        text.append(f'| {s} | {b["n"]} | {b["requested"]} | {b["accepted"]} | {b["gate"]} | {b["capped"]} | {b["steps"]} | {tokens} | {b["clean"]} | {b["plain"]} | {b["mcp"]} |')
    text.extend(["","[Per-attempt flags and costs](diagnostics.csv)","",
        "For a follow-up, align advertised fields with the fixture allowlist, reserve a final answer turn and compare longer response limits on a separately labelled run. Preserve both original arms."])
    tmp=folder/f"flags-{os.getpid()}.tmp"
    with tmp.open("w",encoding="utf8",newline="") as f:
        w=csv.DictWriter(f,fieldnames=sides[0])
        w.writeheader()
        w.writerows(sides)
    tmp.replace(folder/"diagnostics.csv")
    tmp.write_text("\n".join(text)+"\n",encoding="utf8")
    tmp.replace(folder/"SENSITIVITY.md")

if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("directory",type=Path)
    p.add_argument("--watch",action="store_true")
    a=p.parse_args()
    d=a.directory
    while True:
        done=(d/"end.json").exists()
        if (d/"attempts.jsonl").exists():review(d)
        if done or not a.watch:break
        if not psutil.pid_exists(load(d/"process.json")["pid"]):raise RuntimeError("Runner stopped")
        time.sleep(30)
