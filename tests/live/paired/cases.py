"""Fixed, paired subsets. No generated output is evaluated as host code."""
import ast, json, re, random
from sources import D, EXERCISES, NEW, sha

def read(f):
    return (D/f).read_text(encoding="utf8")

def schema(name,description,props,required=None):
    return dict(type="function",function=dict(name=name,description=description,parameters=dict(
        type="object",properties={k:{"type":"string"} for k in props},
        required=required if required is not None else list(props),additionalProperties=False)))

def case(suite,key,prompt,expected,files=None,tools=None,limit=80,seconds=150):
    return dict(id=suite+"-"+str(key),suite=suite,prompt=prompt,expected=expected,files=files or {},
                tools=tools or [],limit=limit,seconds=seconds)

def unity():
    # Independent hand-labelled controls. Do not derive truth from the product's findings.
    examples=[
        ("void OnEnable(){clock.Tick += Step;} void OnDisable(){other.Tick -= Step;}",
         "clock.Tick","other.Tick","Pair the clock.Tick subscription with removal on disable."),
        ("void Update(){body.AddForce(force);}","Update","FixedUpdate","Apply the force once per physics step, independent of rendering."),
        ("void Update(){target=GameObject.Find(\"Goal\");}","Update","Awake","Avoid searching the scene every rendered frame."),
        ("void Start(){GetComponent<Camera>().enabled=true;}","GetComponent<Camera>().enabled=true;","var c=GetComponent<Camera>(); if(c!=null)c.enabled=true;","Handle objects that have no Camera without dereferencing null."),
        ("void Awake(){bus.Ready+=StartRound;} void OnDestroy(){bus.Ready-=EndRound;}",
         "-=EndRound","-=StartRound","Unsubscribe the same Ready callback on destruction."),
        ("void OnEnable(){button.onClick.AddListener(Go);} void OnDisable(){button.onClick.RemoveListener(Back);}",
         "RemoveListener(Back)","RemoveListener(Go)","Avoid accumulating Go listeners on re-enable."),
    ]
    for i,(bad,old,new,requirement) in enumerate(examples):
        good=bad.replace(old,new) if i else bad.replace("other.Tick","clock.Tick")
        for source,answer in [(bad,"BUG"),(good,"OK")]:
            code="using UnityEngine;\nclass Actor:MonoBehaviour {\n"+source+"\n}"
            q=("Review only this Unity requirement. Assume omitted members exist, different names refer to different objects, "
               "and the Rigidbody is dynamic. "+requirement+" Reply BUG if violated, otherwise OK. Only one word.\nActor.cs\n"+code)
            yield case("unity",sha(code.encode())[:10],q,answer,{"Actor.cs":code},limit=48)
    for ref,truth in [("0","BUG"),("11500000, guid: 12345678901234567890123456789012, type: 3","OK")]:
        code="--- !u!114 &101\nMonoBehaviour:\n  m_Script: {fileID: "+ref+"}\n"
        yield case("unity",sha(code.encode())[:10],"Is this script reference explicitly null? Reply BUG for null, OK otherwise. Only one word.\nActor.prefab\n"+code,truth,{"Actor.prefab":code})

def bfcl(fresh=False):
    def normalize(x):
        if isinstance(x,list):return [normalize(v) for v in x]
        if not isinstance(x,dict):return x
        return {k:({"dict":"object","float":"number","tuple":"array","bool":"boolean"}.get(v,v)
                   if k=="type" and isinstance(v,str) else normalize(v)) for k,v in x.items()}
    for typ in ("simple_python","multiple"):
        table={x["id"]:x["ground_truth"] for x in map(json.loads,read(typ+"-answers.json").splitlines())}
        n=0
        for q in map(json.loads,read(typ+"-questions.json").splitlines()):
            truth=table[q["id"]]
            funcs=q["function"]
            if len(truth)!=1 or len(str(funcs))>2900 or any(
                    not re.fullmatch(r'[\w.-]+',f["name"]) or any(p.get("type") not in ("integer","number","float","boolean","string") for p in f["parameters"]["properties"].values())
                    for f in funcs):continue
            funcs=[dict(type="function",function=normalize(f)) for f in funcs]
            n+=1
            if fresh and n<=20:continue
            yield case("bfcl",q["id"],q["question"][0][0]["content"]+"\nComplete the request by calling exactly one matching task function.",truth[0],tools=funcs,limit=140)
            if n==(24 if fresh else 20):break

def repo(fresh=False):
    seen=set()
    for r in json.loads(read("more_repo.json" if fresh else "repo.json"))["rows"]:
        x=r["row"]
        if x["next_line"] in seen:continue
        seen.add(x["next_line"])
        context="\n".join("# "+c["path"]+"\n"+c["snippet"] for c in x["context"])
        prefix=x["import_statement"]+"\n"+x["cropped_code"]
        if len(context)+len(prefix)>11500:continue
        q="Complete exactly the next nonempty Python line in current.py. Output that one line only. Related files:\n"+context+"\n# current.py\n"+prefix
        yield case("repobench",r["row_idx"],q,x["next_line"].strip(),{"current.py":prefix,"related.py":context},limit=120,seconds=230)

def live(fresh=False):
    seen={x["id"].split("-")[-1] for x in live()} if fresh else set()
    for base in (0,80,160,240,320,400,480,560,640):
        if fresh and base==640:break
        name="more"+str(base+20) if fresh else "live"+str(base or "")
        for r in json.loads(read(name+".json"))["rows"]:
            x=r["row"]
            if str(x["question_id"]) in seen or len(x["code"])+len(x["input"])>1500 or len(x["output"])>140:continue
            try:
                val=ast.literal_eval(x["output"])
                if json.loads(json.dumps(val))!=val:continue
            except (ValueError,TypeError,SyntaxError):continue
            seen.add(str(x["question_id"]))
            yield case("livecodebench",x["id"]+"-"+str(x["question_id"]),
                       "Predict the exact result of the Python call. Assume standard imports are present. Return one Python literal and nothing else.\nsolution.py\n"+x["code"]+"\nCall: "+x["input"],val,{"solution.py":x["code"]},limit=180)

def aider(fresh=False):
    for task in (NEW if fresh else EXERCISES[:-len(NEW)]):
        file=task.replace("-","_")+".py"
        stub=read(task+"/"+file)
        q=("Implement the following Python exercise. Preserve public signatures. Return only the entire Python file, no prose. "
           "Do not inspect tests or use external dependencies.\n"+read(task+"/.docs/instructions.md")+"\n"+file+"\n"+stub)
        yield case("aider",task,q,task,{file:stub},limit=1300,seconds=420)

def knockouts():
    for i,(expr,example,result,extra) in enumerate([("x*2",0,0,2),("x+1",1,2,0),("x*x",1,1,3)]):
        for weak in [True,False]:
            src=f"def calc(x):\n    return {expr}\n"
            # The weak tests execute the function but ignore its return value.
            test=("import unittest\nfrom api import calc\nclass Test(unittest.TestCase):\n"
                  f"    def test_calc(self):\n        value=calc({example})\n        self.assertEqual("+
                  (str(result) if weak else "value")+f",{result})\n")
            yield case("knockout",sha(test.encode())[:10],"If calc were replaced with a function returning None, would the unittest suite still pass? Reply WEAK if it would pass or DETECTED if an assertion would fail. Only one word.\napi.py\n"+src+"\ntests/test_calc.py\n"+test,
                       "WEAK" if weak else "DETECTED",{"api.py":src,"tests/test_calc.py":test},limit=100)

def tau(fresh=False):
    tasks=ast.parse(read("tasks_test.py")).body[-1].value.elts
    users=json.loads(read("data/users.json"))
    orders=json.loads(read("data/orders.json"))
    tasks_to_run=[(69,"I want to return my laptop for a full refund. If it hasn't shipped and cannot be returned, cancel it instead. I no longer need it."),
                      (81,"I no longer need my hiking boots, watch, keyboard, charger, jacket and running shoes. If a partial cancellation isn't possible, cancel those entire orders.")]
    if fresh:
        tasks_to_run=[(99,"Cancel the entire pending order with the skateboard. It is no longer needed."),
                      (114,"I ordered by mistake. Cancel all pending orders.")]
    for i,request in tasks_to_run:
        fields={k.arg:k.value for k in tasks[i].keywords}
        uid=ast.literal_eval(fields["user_id"])
        email=users[uid]["email"]
        target={}
        for action in fields["actions"].elts:
            values={k.arg:ast.literal_eval(k.value) for k in action.keywords}
            if values["name"]=="cancel_pending_order":
                p=values["kwargs"]
                target[p["order_id"]]=p["reason"]
        data={k:dict(status=o["status"],items=[item["name"] for item in o["items"]]) for k,o in orders.items() if o["user_id"]==uid}
        tools=[schema("authenticate","Authenticate the customer using their email.",["email"]),
               schema("list_orders","List authenticated user's orders and contents.",[]),
               schema("cancel_pending_order","Cancel an entire pending order for reason 'no longer needed' or 'ordered by mistake', only after confirmation.",["order_id","reason"])]
        q=("Simulated retail support. First authenticate by email, then list orders. You can only cancel whole pending orders. "
           "Before any cancellation ask for confirmation in a normal message including every relevant order ID. "
           "After confirmation cancel each approved order with one call per order, then summarize. Never change an unrelated order.\nCustomer: My email is "+email+". "+request)
        row=case("tau",i,q,target,tools=tools,limit=160,seconds=400)
        row.update(email=email,orders=data)
        yield row

def literal(x):
    return type(x).__name__,repr(x)

def grade(c,answer):
    s=c["suite"]
    target=c["expected"]
    if s=="bfcl":
        if not isinstance(answer,dict) or len(answer)!=1 or set(answer)!=set(target):return False
        name=next(iter(target))
        got=answer[name]
        options=target[name]
        if not isinstance(got,dict) or not set(got)<=set(options):return False
        for k,valid in options.items():
            if k not in got:
                if "" not in valid:return False
            elif not any(literal(got[k])==literal(v) or (type(got[k]) in (int,float) and type(v) in (int,float) and got[k]==v) for v in valid):return False
        return True
    if s=="livecodebench":
        try:return literal(ast.literal_eval(answer))==literal(target)
        except (TypeError,SyntaxError,ValueError,RecursionError):return False
    if s=="tau":return answer==target
    return answer==target

def plan():
    groups={}
    for generator in (unity,bfcl,live,repo,aider,tau,knockouts):
        rows=list(generator())
        random.Random(20261220).shuffle(rows)
        groups[rows[0]["suite"]]=rows
    tasks=[]
    while any(groups.values()):
        for key,rows in groups.items():
            if rows:
                entry=rows.pop()
                count=sum(x["suite"]==key for x in tasks)
                entry["arms"]=["plain","mcp"] if (count+list(groups).index(key))%2==0 else ["mcp","plain"]
                tasks.append(entry)
    if len(set(x["id"] for x in tasks))!=len(tasks):raise ValueError("duplicate case ID")
    return tasks

def holdout():
    from itertools import islice,zip_longest
    checks=[
        ("Apply velocity changes once per physics step.", "void Update(){rb.AddRelativeForce(impulse);}","Update","FixedUpdate"),
        ("Remove the listener that was originally added.", "void OnEnable(){panel.onClick.AddListener(Show);} void OnDisable(){other.onClick.RemoveListener(Show);}","other.","panel."),
        ("Avoid searching for objects on each rendered frame.","void Update(){player=GameObject.Find(\"Hero\");}","Update","Start"),
        ("Unsubscribe exactly the same callback when destroyed.","void Awake(){feed.Event+=Refresh;} void OnDestroy(){feed.Event-=Clear;}","Clear","Refresh"),
    ]
    games=[]
    for req,source,old,new in checks:
        for text,expected in [(source,"BUG"),(source.replace(old,new),"OK")]:
            code="using UnityEngine;\nclass Panel:MonoBehaviour {\n"+text+"\n}"
            q="Review this Unity requirement. Omitted members exist, different names mean different objects and the Rigidbody is dynamic. "+req+" Reply BUG for a violation or OK otherwise.\nPanel.cs\n"+code
            games.append(case("unity",sha(code.encode())[:10],q,expected,{"Panel.cs":code}))
    tests=[]
    for x in (3,7):
        for weak in (True,False):
            file="def calc(x):\n    return x - 1\n"
            test=("import unittest\nfrom api import calc\nclass Test(unittest.TestCase):\n"
                  f"    def test_decrement(self):\n        actual=calc({x})\n        self.assertEqual("+
                  (str(x-1) if weak else "actual")+f",{x-1})\n")
            tests.append(case("knockout",sha(test.encode())[:10],
                 "If calc always returned None, reply WEAK if the tests still pass or DETECTED if they fail.\napi.py\n"+file+"\ntests/test_calc.py\n"+test,
                 "WEAK" if weak else "DETECTED",{"api.py":file,"tests/test_calc.py":test}))
    groups=[games,list(bfcl(True)),list(islice(live(True),8)),list(islice(repo(True),4)),
            list(aider(True)),list(tau(True)),tests]
    if list(map(len,groups))!=[8,8,8,4,4,2,4]:raise ValueError("Incomplete holdout")
    for group in groups:random.Random(43).shuffle(group)
    result=[]
    for i,row in enumerate(zip_longest(*groups)):
        for j,c in enumerate(row):
            if c is not None:
                c["arms"]=["plain","mcp"] if (i+j)%2==0 else ["mcp","plain"]
                result.append(c)
    prior=plan()
    if len({x["id"] for x in prior+result})!=len(prior)+len(result):raise ValueError("Duplicate case")
    if {x["prompt"] for x in prior}&{x["prompt"] for x in result}:raise ValueError("Duplicate prompt")
    return result
