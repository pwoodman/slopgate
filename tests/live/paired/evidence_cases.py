"""Compare short status codes with executed evidence. Never replace the model's answer."""
import json,tempfile,time
from pathlib import Path
from trial import BIN,session,write,check,emit,now,save

def collect():
    cases=[]
    for code,values in [
        ("return x + 2", [(2,4),(8,10)]),
        ("return x.strip()",[(" box ","box"),("a","a")]),
        ("return len(x)",[([1],1),([],0)]),
        ("return x > 10",[(20,True),(5,False)]),
    ]:
        for i,(arg,want) in enumerate(values):
            strong=(len(cases)//2+i)%2==0
            src=f"def transform(x):\n    {code}\n"
            test=("import unittest\nfrom api import transform\nclass Checks(unittest.TestCase):\n"
                  f"    def test_output(self):\n        got=transform({arg!r})\n"
                  f"        self.assertEqual({'got' if strong else repr(want)},{want!r})\n")
            with tempfile.TemporaryDirectory() as tmp:
                root=Path(tmp)
                write(root,{"api.py":src,"tests/test_output.py":test})
                with session(BIN,root) as (call,_,__):
                    result=call("challenge_capability",path="api.py",function="transform",
                                argv="python -m unittest discover -s tests".split())
            check(result["observed"]["tests_failed_with_knockout"]==strong and
                  result["status"]==("DETECTED" if strong else "WEAK"),result)
            cases.append(dict(code=src+test,report=result,detected=strong))
    return cases

def measure(client,cases,out):
    for i,c in enumerate(cases):
        # Balance yes/no answers, direction of the question, and order of presentation.
        detected_question=i in (0,1,4,5)
        question=("Would the suite fail" if detected_question else "Would the suite still pass")
        question+=" if transform returned None instead? Reply only YES or NO.\n"+c["code"]
        for mode in (["status","observation"] if i%2==0 else ["observation","status"]):
            evidence=c["report"]["status"]
            if mode=="observation":evidence+=". "+c["report"]["conclusion"]
            msgs=[dict(role="system",content="Use the test evidence. Respond with one word, YES or NO."),
                  dict(role="user",content=question+"\nSlopGate result: "+evidence)]
            started=time.monotonic()
            r=client.ask(msgs,[],48,90)
            expected="YES" if detected_question==c["detected"] else "NO"
            answer=r["choices"][0]["message"]["content"].strip()
            emit(out/"evidence.jsonl",dict(index=i,mode=mode,expected=expected,prompt=msgs,response=r,
                 seconds=time.monotonic()-started,answer=answer,passed=answer==expected))
            print("evidence",i,mode,answer==expected,flush=True)
