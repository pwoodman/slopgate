"""Download only fixed, public fixture files. Never import repository code on the host."""
import hashlib, json, sys, urllib.request, zipfile
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor

ROOT = Path(__file__).resolve().parents[3]
D = ROOT / "target/q4study"
AIDER = "7e0611e77b54e2dea774cdc0aa00cf9f7ed6144f"
BFCL = "6ea57973c7a6097fd7c5915698c54c17c5b1b6c8"
TAU = "59a200c6d575d595120f1cb70fea53cef0632f6b"
NEW = ("grade-school","wordy","phone-number","list-ops")
EXERCISES = ("proverb","dominoes","transpose","pig-latin","variable-length-quantity","affine-cipher")+NEW
WASI = "5c16423350e8ea3fc91d197ba17a3bff79e3ff17e4378c8e47f8f69be277ae09"
RAW = "https://raw.githubusercontent.com/"
def sha(data):
    return hashlib.sha256(data).hexdigest()

def fixtures():
    paths = {
        "live.json":"https://datasets-server.huggingface.co/rows?dataset=livecodebench%2Fexecution-v2&config=default&split=test&offset=0&length=20",
        "repo.json":"https://datasets-server.huggingface.co/rows?dataset=tianyang%2Frepobench_python_v1.1&config=default&split=cross_file_first&offset=0&length=12",
        "py.zip":"https://github.com/brettcannon/cpython-wasi-build/releases/download/v3.15.3/python-3.15.3-wasi_sdk-33.zip",
    }
    for offset in (80,160,240,320,400,480,560,640):
        paths[f"live{offset}.json"] = paths["live.json"].replace("offset=0",f"offset={offset}")
    paths["more_repo.json"]=paths["repo.json"].replace("offset=0","offset=50")
    for i in (20,100,180,260,340,420,500,580):
        paths[f"more{i}.json"]=paths["live.json"].replace("offset=0",f"offset={i}")
    for key in ["tasks_test.py","wiki.md","data/orders.json","data/users.json"]:
        paths[key] = RAW+"sierra-research/tau-bench/"+TAU+"/tau_bench/envs/retail/"+key
    for key in ["simple_python","multiple"]:
        for name,sub in [("questions",""),("answers","possible_answer/")]:
            paths[key+"-"+name+".json"] = RAW+"ShishirPatil/gorilla/"+BFCL+"/berkeley-function-call-leaderboard/bfcl_eval/data/"+sub+"BFCL_v4_"+key+".json"
    for exercise in EXERCISES:
        p = exercise.replace("-","_")
        for f in [p+".py",p+"_test.py",".docs/instructions.md",".meta/example.py"]:
            paths[exercise+"/"+f] = RAW+"Aider-AI/polyglot-benchmark/"+AIDER+"/python/exercises/practice/"+exercise+"/"+f
    return paths

def fetch(pair):
    key, url = pair
    f = D/key
    if not f.exists():
        with urllib.request.urlopen(url,timeout=40) as r:
            data=r.read()
        f.parent.mkdir(exist_ok=True,parents=True)
        f.write_bytes(data)
    return key,dict(url=url,sha256=sha(f.read_bytes()))

if __name__ == "__main__":
    D.mkdir(parents=True,exist_ok=True)
    with ThreadPoolExecutor(5) as pool:
        records=dict(pool.map(fetch,fixtures().items()))
    if records["py.zip"]["sha256"]!=WASI:
        raise ValueError("WASI archive mismatch")
    with zipfile.ZipFile(D/"py.zip") as z:
        z.extractall(D/"wasi")
    (D/"sources.json").write_text(json.dumps(records,indent=2))
    print(len(records),"fixtures")
