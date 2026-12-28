"""Recompute paired results using recorded traces only. Do not score missing arms."""
import json, csv, statistics, hashlib, math, sys
from pathlib import Path
from collections import Counter, defaultdict

def load(p):
    return json.loads(p.read_bytes())

def summarize(folder):
    plan=load(folder/"manifest.json")
    indexed={r["id"]:r for r in plan["cases"]}
    rows=[json.loads(s) for s in (folder/"attempts.jsonl").read_text(encoding="utf8").splitlines() if s.strip()]
    by=defaultdict(dict)
    tools=defaultdict(Counter)
    for row in rows:
        key=row["id"]
        assert key in indexed and row["arm"] not in by[key]
        raw=(folder/row["trace"]).read_bytes()
        assert hashlib.sha256(raw).hexdigest()==row["trace_sha"]
        events=[json.loads(s) for s in raw.splitlines()]
        assert events[-1]["kind"]=="graded" and events[0]["kind"]=="input"
        assert events[-1]["row"]=={k:v for k,v in row.items() if k not in ("trace_sha","utc")}
        assert len([e for e in events if e["kind"]=="tool"])==row["tool_calls"]
        if row["usage_complete"]:
            for k in ["prompt_tokens","completion_tokens"]:
                assert sum(e["usage"][k] for e in events if e["kind"]=="response")==row[k]
        for e in events:
            if e["kind"]!="tool":continue
            tools[e["name"]].update(calls=1,repeats=int(e["repeated"]),errors=int(e["error"]),ms=round(e["seconds"]*1000))
        by[key][row["arm"]]=row
    pairs=[]
    for key,arms in by.items():
        if len(arms)!=2:continue
        x,y=arms["plain"],arms["mcp"]
        assert x["prompt_sha"]==y["prompt_sha"]
        valid="infra" not in (x["status"],y["status"])
        result=("both" if x["passed"] else "win") if y["passed"] else ("loss" if x["passed"] else "neither")
        pair=dict(id=key,suite=x["suite"],first=indexed[key]["arms"][0],outcome=result if valid else "infra",
                  mcp_used=y["mcp_calls"],tools=" ".join(y["tools"]),plain_error=x["failure"],mcp_error=y["failure"])
        for arm,r in arms.items():
            for k in ["status","seconds","requests","tool_calls","invalid_calls","repeats","prompt_tokens","completion_tokens",
                      "cached_tokens","usage_complete","context_peak","truncated","model_s","tool_s","peak_rss","trace"]:
                pair[arm+"_"+k]=r[k]
        pairs.append(pair)
    if pairs:
        with (folder/"pairs.csv").open("w",newline="",encoding="utf8") as f:
            w=csv.DictWriter(f,fieldnames=list(pairs[0]))
            w.writeheader()
            w.writerows(pairs)
    groups={}
    for suite in sorted({c["suite"] for c in plan["cases"]}):
        valid=[p for p in pairs if p["suite"]==suite and p["outcome"]!="infra"]
        counts=Counter(x["outcome"] for x in valid)
        paired=[p for p in valid if p["plain_usage_complete"] and p["mcp_usage_complete"]]
        groups[suite]=dict(planned=sum(c["suite"]==suite for c in plan["cases"]),pairs=len(valid),
            wins=counts["win"],losses=counts["loss"],plain=counts["both"]+counts["loss"],mcp=counts["both"]+counts["win"],
            mcp_used=sum(bool(p["mcp_used"]) for p in valid),token_pairs=len(paired))
        for arm in ["plain","mcp"]:
            groups[suite][arm+"_s"]=round(sum(p[arm+"_seconds"] for p in valid),2)
            groups[suite][arm+"_tokens"]=sum(p[arm+"_prompt_tokens"]+p[arm+"_completion_tokens"] for p in paired)
    summary=dict(attempts=len(rows),complete_pairs=len(pairs),unpaired=[k for k,v in by.items() if len(v)!=2],
                 missing_usage=sum(not r["usage_complete"] for r in rows),groups=groups,tools=tools,
                 failures=Counter(r["failure"] for r in rows if r["failure"]),
                 status=Counter(r["status"] for r in rows))
    tmp=folder/"summary.tmp"
    tmp.write_text(json.dumps(summary,indent=2),encoding="utf8")
    tmp.replace(folder/"summary.json")
    return summary

if __name__=="__main__":
    print(json.dumps(summarize(Path(sys.argv[1])),indent=2))
