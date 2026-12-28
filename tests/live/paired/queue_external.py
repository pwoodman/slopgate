"""Stage only public task identifiers. This does not run tasks or expose solutions to an agent."""
import hashlib, json, shutil, urllib.request
from sources import D

def stage():
    urls={}
    def fetch(url):
        with urllib.request.urlopen(url,timeout=40) as r:
            raw=r.read()
        urls[url]=hashlib.sha256(raw).hexdigest()
        return json.loads(raw)
    plans={}
    for suite,repo in [("swe_bench_verified","princeton-nlp/SWE-bench_Verified"),
                       ("swe_bench_pro","ScaleAI/SWE-bench_Pro")]:
        data=fetch("https://datasets-server.huggingface.co/rows?dataset="+repo.replace("/","%2F")+
                   "&config=default&split=test&offset=0&length=5")
        plans[suite]=[{k:r["row"][k] for k in ("instance_id","repo","base_commit")} for r in data["rows"]]
    rev="3bfa2d17161485ac92f5c40abc1a585e2b8460a7"
    data=fetch("https://api.github.com/repos/harbor-framework/terminal-bench/git/trees/"+rev+"?recursive=1")
    plans["terminal_bench"]=[x["path"].split("/")[1] for x in data["tree"]
        if x["path"].startswith("tasks/") and x["path"].endswith("/task.toml") and x["path"].split("/")[1] in
        ("batched-eval-parity","cad-model","cargo-flight-dispatch","ctr-optimization","bun-sourcemap-leak")]
    apps=fetch("https://raw.githubusercontent.com/xlang-ai/OSWorld/ecd798ee4e88f66c1ed6e9fe73b885b05aaf3a42/evaluation_examples/test_all.json")
    plans["osworld"]=[f"{app}/{ids[0]}" for app,ids in apps.items() if ids][:5]
    if any(len(v)!=5 for v in plans.values()):
        raise ValueError("Upstream task selection changed")
    D.mkdir(parents=True,exist_ok=True)
    result=dict(status="unscored",sources=urls,planned=plans,
                executables={k:shutil.which(k) for k in ("docker","podman","harbor","vmrun","VBoxManage","qemu-system-x86_64")})
    (D/"external.json").write_text(json.dumps(result,indent=2))
    print(result["executables"])

if __name__=="__main__":
    stage()
