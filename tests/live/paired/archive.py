"""Validate a completed local study and preserve inputs, runner and evidence in one private archive."""
import argparse, hashlib, zipfile, sys
from pathlib import Path
from sources import D, ROOT
from report import load, summarize
from insights import render, psutil
from sensitivity import review

HERE=Path(__file__).resolve().parent

def archive(folder,dest):
    if not __debug__:raise RuntimeError("Enable assertions for trace validation")
    manifest=load(folder/"manifest.json")
    end=load(folder/"end.json")
    results=summarize(folder)
    render(folder)
    review(folder)
    if end["reason"]=="complete" and (len(manifest["cases"])!=results["complete_pairs"] or results["unpaired"]):
        raise ValueError("Incomplete run reported as complete")
    files={}
    def add(p,key,expected=None):
        digest=hashlib.sha256(p.read_bytes()).hexdigest()
        if expected and digest!=expected:raise ValueError(f"File changed since preflight: {key}")
        files[key]=(p,digest)
    for file,sha in manifest["code"].items():add(HERE/file,"tests/live/paired/"+file,sha)
    for file in HERE.iterdir():
        if file.is_file() and file.name not in manifest["code"]:add(file,"tests/live/paired/"+file.name)
    add(ROOT/"tests/automation.py","tests/automation.py")
    for file,row in manifest["source"].items():add(D/file,"target/q4study/"+file,row["sha256"])
    for file in ("external.json","sources.json","model.json"):
        if (D/file).exists():add(D/file,"target/q4study/"+file)
    for file in folder.rglob("*"):
        if file.is_file() and file.suffix in (".json",".jsonl",".log",".md",".csv"):
            add(file,"results/"+file.relative_to(folder).as_posix())
    for ext in (".stderr",".stdout"):
        file=folder.with_name(folder.name+ext)
        if file.exists():add(file,"results/runner"+ext)
    with zipfile.ZipFile(dest,"x",compression=zipfile.ZIP_DEFLATED) as z:
        for key,(file,sha) in files.items():z.write(file,key)
        z.writestr("SHA256SUMS","".join(f"{v[1]}  {k}\n" for k,v in files.items()))
    with zipfile.ZipFile(dest) as z:
        for name,(_,sha) in files.items():
            if hashlib.sha256(z.read(name)).hexdigest()!=sha:raise ValueError(name)
    print(end,results["complete_pairs"],"pairs",len(files),"verified files",dest)

if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("directory",type=Path)
    parser.add_argument("destination",type=Path)
    parser.add_argument("--wait",action="store_true")
    a=parser.parse_args()
    if a.wait and not (a.directory/"end.json").exists():
        p=psutil.Process(load(a.directory/"process.json")["pid"])
        if "trial.py" not in " ".join(p.cmdline()):raise RuntimeError("Unexpected PID")
        p.wait(timeout=8*3600)
    archive(a.directory,a.destination)
