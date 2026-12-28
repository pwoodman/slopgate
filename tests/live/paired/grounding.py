"""Exploratory follow-up. Measure interpretation of existing public knockout reports.
No production state, scores or previous model outputs are rewritten.
"""
import argparse,json,re,subprocess,time
from collections import Counter
from pathlib import Path
from trial import BIN, D, load, save, emit, serve, calibrate, check, digest, now

def main():
    p=argparse.ArgumentParser()
    p.add_argument("study",type=Path)
    p.add_argument("out",type=Path)
    p.add_argument("--server",type=Path,default=Path("D:/Tools/llama-b13418/llama-server.exe"))
    p.add_argument("--model",type=Path,default=Path.home()/"Documents/Codex/Models/Qwen4-UB-Q4_K_XL/Qwen4-35B-A3B-UB-Q4_K_XL.gguf")
    p.add_argument("--layers",type=int,default=12)
    a=p.parse_args()
    check((a.study/"end.json").is_file(),"Run after the independent study finishes")
    manifest=load(a.study/"manifest.json")
    check(digest(BIN)==manifest["binary"] and digest(a.server)==manifest["server"] and
          digest(a.model).lower()==manifest["model"]["hash"].lower(),"different runtime")
    a.out.mkdir(exist_ok=False)
    cases=load(a.study/"evidence-cases.json")["cases"]
    result={"direct":Counter(),"grounded":Counter()}
    proc,client,cmd=serve(a,a.out)
    try:
        one,two=calibrate(client,proc)
        check(one["choices"][0]["message"]["content"].strip()=="READY","bad server")
        for i,c in enumerate(cases):
            for j,question in enumerate(["Did the tests fail when the function was disabled?",
                                         "Did the tests still pass when the function was disabled?"]):
                record=c["report"]
                user=("Public project:\n"+c["code"]+"\nExecuted tool result:\n"+json.dumps(record,separators=(",",":"))+
                      "\nQuestion: "+question)
                expected="YES" if bool(record["observed"]["tests_failed_with_knockout"])==(j==0) else "NO"
                order=["direct","grounded"] if (i+j)%2==0 else ["grounded","direct"]
                for mode in order:
                    system=("Use the executed result. Answer YES or NO only." if mode=="direct" else
                        "First state what happened to the tests in the experiment in one sentence. "
                        "Then answer the question on the last line with just YES or NO.")
                    messages=[dict(role="system",content=system),dict(role="user",content=user)]
                    t=time.monotonic()
                    reply=client.ask(messages,[],128,90)
                    text=reply["choices"][0]["message"]["content"].strip()
                    lines=text.splitlines()
                    conform=(len(lines)==1 if mode=="direct" else len(lines)>=2)
                    answer=lines[-1].strip() if lines else ""
                    ok=conform and answer==expected
                    result[mode].update(cases=1,correct=int(ok),tokens=reply["usage"]["total_tokens"],
                        invalid=int(not conform or answer not in ("YES","NO")))
                    emit(a.out/"followup.jsonl",dict(case=i,question=j,mode=mode,expected=expected,
                         prompt=messages,reply=reply,format=conform,passed=ok,seconds=time.monotonic()-t))
                    print(i,j,mode,ok,flush=True)
    finally:
        proc.terminate()
        try:proc.wait(10)
        except subprocess.TimeoutExpired:proc.kill()
    save(a.out/"end.json",dict(end=now(),results=result,script=digest(Path(__file__)),
                             trace=digest(a.out/"followup.jsonl")))

if __name__=="__main__":main()
