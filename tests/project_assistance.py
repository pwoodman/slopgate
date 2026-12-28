"""Exercise cross-file, framework, recovery and dependency behavior via actual MCP calls."""

import argparse
import hashlib
import json
import tempfile
from pathlib import Path

from automation import check, session, write


def reviews(binary, root):
    cases = [
        ("mixed.cs", "class A:MonoBehaviour{} class Other{void Update(){body.AddForce(v);}}", set()),
        ("listener.cs", "class C:MonoBehaviour{void OnEnable(){button.onClick.AddListener(Go);} void OnDisable(){other.onClick.RemoveListener(Go);}}", {"unity_event"}),
        ("clean.cs", "class C:MonoBehaviour{void OnEnable(){button.onClick.AddListener(Go);} void OnDisable(){button.onClick.RemoveListener(Go);}}", set()),
        ("physics.cs", "class C:MonoBehaviour{void Update(){body.AddRelativeForce(v);GetComponentInParent<Camera>().enabled=true;}}", {"unity_physics","unity_reference"}),
        ("layout.tsx", "useLayoutEffect(()=>{window.addEventListener('resize',tick);return ()=>window.removeEventListener('scroll',tick)},[])", {"react_effect"}),
        ("event.tsx", "useEffect(()=>{window.addEventListener('resize',tick);return ()=>window.removeEventListener('resize',other)},[])", {"react_effect"}),
        ("ghost.tsx", "useEffect(()=>{window.addEventListener('resize',tick);/* return ()=>window.removeEventListener('resize',tick) */},[])", {"react_effect"}),
        ("world.unity", "--- !u!114 &1\nMonoBehaviour:\n  m_Script: {fileID: 0}\n", {"unity_missing_script"}),
        ("actor.prefab", "--- !u!114 &1\nMonoBehaviour:\n  m_Script: {fileID: 11500000, guid: abc, type: 3}\n", set()),
        ("comment.js", "const header = req.headers; // x-tenant-id\n", set()),
        ("other.cs", "class C:MonoBehaviour{void OnEnable(){bus.Tick += Run;} void OnDisable(){otherbus.Tick -= Run;}}", {"unity_event"}),
        ("sample.ts", "/*\n Invoice.update(req.body);\n*/ const demo='return fetch(url)';", set()),
        ("sample.tsx", "export function Page(){useEffect(()=>{window.addEventListener('scroll',tick)},[]);return <div/>}", {"react_effect"}),
        ("page.tsx", "useEffect(()=>{window.addEventListener('scroll',tick);return ()=>window.removeEventListener('scroll',tick)},[])", set()),
        ("safe.cs", 'class C:MonoBehaviour{void Start(){GameObject.Find("A");} void Update(){} void OnEnable(){e.Tick += Run;} void OnDisable(){e.Tick -= Run;}}', set()),
        ("actor.cs", 'class C:MonoBehaviour{void Update(){body.AddForce(v); GetComponent<Camera>().enabled=true;} void OnEnable(){bus.Tick += Move;} void OnDisable(){bus.Draw -= Paint;}}', {"unity_event", "unity_physics", "unity_reference"}),
        ("node.gd", 'extends Node\nfunc _ready():\n    get_node("Player")\nfunc _process(delta):\n    pass\nfunc _physics_process(delta):\n    move_and_slide()\n', {"godot_reference"}),
        ("mesh.js", 'const mat = new THREE.MeshBasicMaterial(); mat.dispose();', set()),
        ("api.py", 'from fastapi import FastAPI\napp=FastAPI()\n@app.get("/")\nasync def route():\n    return requests.get(url)\n', {"fastapi_blocking"}),
        ("quiet.py", 'from fastapi import FastAPI\nasync def route():\n    return "requests.get(url)"\ndef helper():\n    return requests.get(url)\n', set()),
    ]
    write(root, {p: source for p, source, _ in cases})
    with session(binary, root) as (call, _, __):
        for path, _, expected in cases:
            data = call("probe", kind="review", target=path)
            check({i["check"] for i in data["items"]} == expected, (path, data))
        write(root, {"dynamic.py": "def _public(): pass\ndef _cb(): pass\ndef _dead(): pass\n__all__=['_public']\ngetattr(plugin,'_cb')\n",
                     "exports.ts": "const handler=()=>1; const exposed=2; export {exposed}; export const hooks={handler};"})
        for path, expected in [("dynamic.py", {"_dead"}), ("exports.ts", set())]:
            data = call("probe", kind="unused", target=path)
            check({v["name"] for v in data["items"]} == expected, data)
        for path, _, expected in cases:
            if expected and not path.endswith(".unity"):
                page = call("inspect", path=path)
                check("review" in page, (path, page))
        write(root, {"callbacks.py": "def _hook(): pass\ndef _other(): pass\nregister_callback('_hook')\n# hasattr(plugin, '_other')\n"})
        unused = call("probe", kind="unused", target="callbacks.py")
        check([i["name"] for i in unused["items"]] == ["_other"], unused)
        write(root, {"gpu.js": "const fx=new THREE.EffectComposer(renderer);other.dispose();",
                     "ref.prefab": "--- !u!114 &4\nMonoBehaviour:\n  m_Script: {fileID: 11500000, guid: " + "0"*32 + ", type: 3}\n"})
        for path, key in [("gpu.js", "three_resource"), ("ref.prefab", "unity_missing_script")]:
            report = call("probe", kind="lifecycle", target=path)
            check(report["items"][0]["check"] == key, report)
        write(root, {"gpu.js": "const fx=new THREE.EffectComposer(renderer);fx.dispose();"})
        check(not call("probe", kind="lifecycle", target="gpu.js")["items"], "stale GPU finding")
        for path, kind in [("callbacks.py","review"),("actor.cs","lifecycle"),("gpu.js","lifecycle"),("ref.prefab","lifecycle"),("page.tsx","review")]:
            report=call("probe",kind="auto",target=path)
            check(report["check"]==kind,report)
            full=call("probe",kind="auto",target=path,full=True)
            check(full["items"]==report.get("items",[]) and report["total"]==full["total"],report)
        before = call("inspect", path="actor.cs")
        check("review" in before and "text" not in before, before)
        write(root, {"actor.cs": "class C:MonoBehaviour{void FixedUpdate(){body.AddForce(v);}}"})
        check("review" not in call("inspect", path="actor.cs"), "stale hint")


def contracts(binary, root):
    write(root, {"api.py": "def price(value): return value\n",
                 "caller.py": "from api import price as charge\ncharge(value=1)\n",
                 "api.ts": "export function oldName(){return 1;}\n",
                 "caller.ts": "import {oldName as run} from './api.ts'; run();\n"})
    with session(binary, root) as (call, _, __):
        call("begin_task", title="rename APIs", scope=["api.py", "api.ts"])
        write(root, {"api.py": "def price(amount): return amount\n",
                     "api.ts": "export function newName(){return 1;}\n"})
        report = call("verify_slop", full=True)
        check({h["path"] for h in report["findings"] if h["slug"] == "contract_change"}
              == {"caller.py", "caller.ts"}, report)
        write(root, {"caller.py": "from api import price as charge\ncharge(amount=1)\n",
                     "caller.ts": "import {newName as run} from './api.ts'; run();\n"})
        report = call("verify_slop", full=True)
        check(not any(h["slug"] == "contract_change" for h in report["findings"]), report)


        write(root, {"pkg/api.py": "def fetch(value): return value\n",
                     "pkg/caller.py": "from .api import fetch as get\nget(value=2)\n",
                     "pkg/alias.py": "from . import api as client\nclient.fetch(value=2)\n",
                     "outside.py": "import pkg.api as lib\nlib.fetch(value=1)\n",
                     "src/use.ts": "import * as api from './lib'; api.old(); api.get(1);",
                     "src/lib.ts": "export function old(){} export function get(x:number){return x;}"})
        call("begin_task", title="change module APIs", scope=["pkg/api.py", "src/lib.ts"])
        write(root, {"pkg/api.py": "def fetch(amount): return amount\n",
                     "src/lib.ts": "export function get(x:number,y:number){return x+y;}"})
        report = call("check_callers")
        check(sorted(f["path"] for f in report["findings"]) ==
              ["outside.py","pkg/alias.py","pkg/caller.py","src/use.ts","src/use.ts"], report)
        write(root, {"pkg/caller.py": "from .api import fetch as get\nget(amount=2)\n",
                     "pkg/alias.py": "from . import api as client\nclient.fetch(amount=2)\n",
                     "outside.py": "import pkg.api as lib\nlib.fetch(amount=1)\n",
                     "src/use.ts": "import * as api from './lib'; api.get(1,2);"})
        check(call("check_callers")["total"] == 0, "stale namespace references")


def dependencies(binary, root):
    paths = {"": {}, "packages/site": {"dependencies": {"ui": "^2.0.0"}},
             "node_modules/ui": {"version": "2.1.0", "dependencies": {"leaf": ">=2.0.0 <3.0.0"}},
             "node_modules/leaf": {"version": "1.3.1", "dependencies": {"ui": "^2.0.0"}}}
    write(root, {"packages/site/package.json": json.dumps(paths["packages/site"]),
                 "package-lock.json": json.dumps({"packages": paths}),
                 "Cargo.toml": '[workspace]\nmembers=["crates/*"]\n[workspace.dependencies]\ncorelib="~1.4"\n',
                 "Cargo.lock": '[[package]]\nname="corelib"\nversion="1.6.2"\ndependencies=["leaf"]\n[[package]]\nname="leaf"\nversion="1.0.0"\n',
                 "crates/child/Cargo.toml": '[dependencies]\ncorelib.workspace=true\n'})
    with session(binary, root) as (call, _, __):
        for path, edges in [("packages/site/package.json", 2), ("crates/child/Cargo.toml", 1)]:
            data = call("probe", kind="dependencies", target=path)
            check(data["total"] == 1 and data["workspace_lock"] and data["edges_seen"] == edges, data)
        data = call("probe", kind="dependencies", target="Cargo.toml")
        check(data["total"] == 1 and data["direct"] == 1 and data["ranges_checked"] == 1, data)
        paths["node_modules/leaf"]["version"] = "2.8.1"
        write(root, {"package-lock.json": json.dumps({"packages": paths})})
        data = call("probe", kind="dependencies", target="packages/site/package.json")
        check(data["total"] == 0 and data["edges_seen"] == 2, data)
        paths["node_modules/ui"]["version"] = "3.0.0"
        write(root, {"package-lock.json": json.dumps({"packages": paths})})
        data = call("probe", kind="dependencies", target="packages/site/package.json")
        check(data["total"] == 2, data)
        paths["packages/site"]["dependencies"]["ui"] = "^2.0.0 || ~3.0.0"
        paths["node_modules/leaf"]["dependencies"] = {"ui":"https://example.invalid/ui"}
        write(root, {"packages/site/package.json": json.dumps(paths["packages/site"]),
                     "package-lock.json": json.dumps({"packages": paths})})
        data = call("probe", kind="dependencies", target="packages/site/package.json")
        check(data["total"] == 0 and data["ranges_unverified"] == 1, data)
        nested = {"": {}, "apps/a": {"dependencies": {"ui": "workspace:2.x"}},
                  "node_modules/ui": {"link": True, "resolved": "packages/ui"},
                  "packages/ui": {"version": "2.1.0", "dependencies": {"leaf": "1.0.0 - 2.0.0"}},
                  "node_modules/leaf": {"version": "2.0.0"}}
        target = "nested/apps/a/package.json"
        write(root, {target: json.dumps(nested["apps/a"]),
                     "nested/package-lock.json": json.dumps({"packages": nested})})
        data = call("probe", kind="dependencies", target=target)
        check(data["workspace_lock"] and data["ranges_checked"] == 2 and not data["total"], data)
        nested["node_modules/leaf"]["version"] = "2.0.1"
        write(root, {"nested/package-lock.json": json.dumps({"packages": nested})})
        data = call("probe", kind="dependencies", target=target)
        check(data["total"] == 1 and data["items"][0]["required_by"] == "packages/ui", data)
        write(root, {"package.json": "{"})
        err = call("probe", kind="dependencies", target="package.json", fail=True)
        check(err["code"] == "dependencies" and err["next"], err)


def layout(binary, root):
    write(root, {"package.json": '{"dependencies":{"next":"15","react":"19"}}',
                 "ProjectSettings/ProjectVersion.txt": "m_EditorVersion: 6",
                 "project.godot": "config_version=5", "requirements.txt": "fastapi>=0.110",
                 "src/main.tsx": "export default 1", "src/api.py": "x=1", "tests/test_api.py": "x=2"})
    frameworks = {"unity", "react", "nextjs", "fastapi", "godot"}
    for cached in [False, True]:
        with session(binary, root) as (call, _, __):
            for name in frameworks:
                profile = call("probe", kind="profile", target=name)
                check(profile["detected"] and len(profile["checks"]) == 3, profile)
                if name == "react":
                    check("src/main.tsx" in profile["files"], profile)
            data = call("probe", kind="project", target="src/api.py")["layout"]
            check("src/main.tsx" in data["entry_points"] and "test_*.py" in data["test_patterns"], data)
            check(data["cached"] == cached and set(data["frameworks"]) == frameworks, data)
    write(root, {"package.json": "{}"})
    with session(binary, root) as (call, _, __):
        data = call("probe", kind="project", target="src/api.py")["layout"]
        check(not data["cached"] and "react" not in data["frameworks"], data)


def guidance(binary, root):
    write(root, {
        "pkg/ledger.py":"def cents(v, *, rounding='down'):\n    return int(v * 100)\n",
        "pkg/report.py":"from .ledger import cents as cost\namount = cost(1.02, rounding='up')\n",
        "tests/test_ledger.py":"import pkg.ledger as money\nimport unittest\nclass Example(unittest.TestCase):\n    def test_price(self):\n        self.assertEqual(money.cents(2),201)\n",
        "noise.py":"from pkg.ledger import cents\n# cents(1)\nlabel = 'cents(2)'\n",
        "other.py":"from unrelated import cents\nprice=cents(42)\n",
    })
    with session(binary,root) as (call,send,_):
        page=call("begin_task",title="Check users of cents",scope=["pkg/ledger.py"],read=["pkg/ledger.py","pkg/report.py","tests/test_ledger.py"])["inspection"]
        sites=page["call_sites"]
        check(len(sites)==2 and "cost(1.02" in sites[0] and "assertEqual(money.cents" in sites[1],page)
        check("rounding='down'" in sites[0] and "pkg/report.py:2" in sites[0],sites)
        reply=send("tools/call",{"name":"inspect","arguments":{"path":"pkg/report.py","also":["pkg/ledger.py"]}})
        check("Imported calls" in reply["content"][0]["text"],reply)
        check("text" not in reply["structuredContent"] and reply["structuredContent"]["call_sites"],reply)
        page=call("inspect",path="pkg/ledger.py",also=["noise.py","other.py"],full=True)
        check("call_sites" not in page,page)
        write(root,{"pkg/ledger.py":"def cents(v):\n    return v\n"})
        page=call("inspect",path="pkg/report.py",also=["pkg/ledger.py"],full=True)
        check("cents(v)" in page["call_sites"][0],page)
        write(root, {
            "ui/math.ts":"export const add = (x: number, by = 1) => x + by;\nexport function clamp(x: number) { return x; }",
            "ui/order.ts":"import {add as raise} from './math';\nconst value = raise(2, 3);\n// raise(0)\n",
            "ui/view.tsx":"import * as calc from './math';\nconst amount = calc.clamp(3);",
            "wrong.ts":"import {add} from '../ui/math'; add(4);",
        })
        page=call("inspect",path="ui/math.ts",also=["ui/order.ts","ui/view.tsx"])
        sites=page["call_sites"]
        check(len(sites)==2 and "add(x: number" in sites[0] and "raise(2, 3)" in sites[0] and "calc.clamp" in sites[1],page)
        check("call_sites" not in call("inspect",path="ui/math.ts",also=["wrong.ts"]),"unrelated import")
        write(root, {
            "store.py":"class Store:\n    @staticmethod\n    def open(key): pass\n    def put(self,key,*,ttl): pass\n",
            "use.py":"from store import Store as DB\ndef fill():\n    s=DB()\n    s.put('sku',ttl=4)\n    s=other\n    s.put('skip')\n    DB.open('cache')\n",
        })
        sites=call("inspect",path="use.py",also=["store.py"])["call_sites"]
        check(len(sites)==3 and "Store.put(self,key,*,ttl)" in sites[1] and "Store.open(key)" in sites[2],sites)
        write(root, {"shadow.py":"from store import Store as DB\ndef fill(DB):\n    s=DB()\n    s.put('other',ttl=2)\n"})
        shadow=call("inspect",path="shadow.py",also=["store.py"],full=True)
        check("call_sites" not in shadow,shadow)
        for msg,word in [("AssertionError: 'Done' != 'Done.'","punctuation"),
                         ("AssertionError: 'ab  cd' != 'ab cd'","whitespace"),
                         ("AssertionError: Lists differ: [1,2] != [2,1]","reversal"),
                         ("AssertionError: Lists differ: [1,2] != [1,3]","element"),
                         ("TypeError: save() got an unexpected keyword argument 'when'","keyword"),
                         ("IndexError: missing","bounds")]:
            d=call("probe",kind="diagnose",target=msg)
            check(d["evidence"]=="reported" and not d["gate_evidence"] and word in d["next"],d)
        d=call("probe",kind="diagnose",target="PASS")
        check(d["kind"]=="unknown" and not d["gate_evidence"],d)
        call("probe",kind="diagnose",target="x"*16385,fail=True)
        write(root,{"tests/test_ledger.py":"import unittest\nclass Example(unittest.TestCase):\n    def test_text(self):\n        self.assertEqual('Done','Done.')\n"})
        reply=send("tools/call",{"name":"run_smart","arguments":{"argv":"python -m unittest discover -s tests".split()}})
        check("punctuation" in reply["content"][0]["text"] and reply["structuredContent"]["status"]=="FAIL",reply)


def focused_repair(binary, root):
    code=("class Price:\n    @staticmethod\n    def total(x):\n        return 0\n\n"
          "class Other:\n    def total(self, x):\n        return -1\n")
    tests=("import unittest\nfrom api import Price\nclass Check(unittest.TestCase):\n"
           "    def test_one(self):\n        self.assertEqual(Price.total(1), 1)\n"
           "    def test_zero(self):\n        self.assertEqual(Price.total(0), 0)\n")
    write(root,{"api.py":code,"tests/test_price.py":tests})
    argv="python -m unittest discover -s tests".split()
    with session(binary,root) as (call,send,_):
        call("begin_task",title="Verify price total",scope=["api.py","tests/test_price.py"])
        start=call("run_smart",argv=argv,full=True)
        check(start["status"]=="FAIL",start)
        check("Price.total" in start["repair_hint"] and "Other.total" not in start["repair_hint"],start)
        request=dict(kind="repair",target="api.py",caller="tests/test_price.py",sample=start["stderr_preview"])
        info=call("probe",**request)
        check(not info["gate_evidence"] and info["cases"][0]["case"]=="Check.test_one",info)
        check([t["symbol"] for t in info["candidates"]] == ["Price.total"], info)
        check("AssertionError:" in info["cases"][0]["reported"], info)
        check("Price.total(1)" in info["cases"][0]["public_example"], info)
        call("probe",fail=True,**dict(request,sample="x"*16385))
        call("probe",fail=True,**dict(request,caller="api.py"))
        call("probe",fail=True,**dict(request,caller="../outside.py"))
        inert=call("probe",**dict(request,sample='  File "/outside/hidden.py", line 5, in test_other'))
        check(not inert["cases"] and not inert["candidates"],inert)
        patch=dict(path="api.py",expected_hash=info["expected_hash"],symbol="Price.total")
        sample = "test_zero (test_price.Check.test_zero) ... ok\n" + request["sample"]
        preview = dict(request, sample=sample, symbol="Price.total", replacement="def total(x): return 1")
        report = call("probe", **preview)
        risk = report["regression_risks"][0]
        check(risk["kind"] == "constant_return" and risk["recheck"]["reported_pass"]
              and risk["recheck"]["case"] == "Check.test_zero", report)
        check(report["expected_hash"] == patch["expected_hash"] and not report["gate_evidence"]
              and (root/"api.py").read_text() == code, report)
        conflict = call("probe", **dict(preview, sample=sample + "\ntest_zero (test_price.Check.test_zero) ... FAIL"))
        check(not any(c.get("reported_pass") for c in conflict["contracts"]), conflict)
        call("probe", fail=True, **request, symbol="Price.total")
        call("probe", fail=True, **request, replacement="def total(x): return 1")
        call("probe", fail=True, **dict(preview, replacement="def total(y): return y"))
        for bad in ["@classmethod\ndef total(x): return x", "    def total(x):\nreturn 1",
                    "def total(x):\n    return (", "def total(x,y): return 1",
                    "def total(x): return x\nunrelated=0", "def total(x):\n    return 0",
                    "def different(x): return x", "def total(x):", 'def total(x): return """first\nlast"""', "def total(x):\n    if x:"]:
            call("patch_exact",fail=True,**patch,replace=bad)
            check((root/"api.py").read_text()==code, bad)
        call("patch_exact",fail=True,**patch,replace="def total(x): return x",search="return 0")
        changed=call("patch_exact",**patch,replace="    @staticmethod\n    def total(x):\n        return 1")
        check((root/"api.py").read_text()==code.replace("return 0","return 1"),changed)
        check(changed["regression_risks"][0]["kind"] == "constant_return", changed)
        call("patch_exact",fail=True,**patch,replace="def total(x): return x")
        result=send("tools/call",{"name":"run_smart","arguments":{"argv":argv}})
        check("test_zero" in str(result["structuredContent"].get("newly_failing")) and
              "Previously passing" in result["content"][0]["text"],result)
        fixed=call("patch_exact",**dict(patch,expected_hash=changed["after_hash"]),
                   replace="def total(x):\n    return x",run=argv)
        check(fixed["run"]["status"]=="PASS",fixed)
        # An unrelated task must never inherit regression warnings.
        call("begin_task", title="Next task", scope=["api.py","tests/test_price.py"])
        run=call("patch_exact",**dict(patch,expected_hash=fixed["after_hash"]),
                 replace="def total(x):\n    return 0",run=argv)
        check(run["run"]["status"]=="FAIL" and "newly_failing" not in run["run"],run)
        # Explicit local class calls can resolve dynamically. Warn without
        # rejecting the edit or treating a string as an executable call.
        proposed=("def total(x):\n    # Other.comment()\n    note='Other.string()'\n"
                  "    return Other.missing(x) if x else Other.total(None, x)")
        raw=send("tools/call",dict(name="patch_exact",arguments=dict(
            patch,expected_hash=run["after_hash"],replace=proposed)))
        check(raw["structuredContent"]["unresolved_local_calls"]==["Other.missing"]
              and "Other.missing" in raw["content"][0]["text"], raw)
        second=call("patch_exact",**dict(patch,expected_hash=raw["structuredContent"]["after_hash"]),
                    replace=proposed.replace("if x else", "if x > 0 else"))
        check("unresolved_local_calls" not in second,second)


def repair_preview(binary, root):
    source = """class Board:
    def __init__(self):
        self.items = {}

    def key(self, label):
        return label.casefold()

    def add(self, label):
        key = self.key(label)
        if len(self.items) >= 5:
            raise ValueError("full")
        self.items[key] = label

    def remove(self, label):
        key = self.key(label)
        if key not in self.items:
            raise KeyError(label.strip())
        return self.items.pop(key)

    def labels(self):
        return list(self.items.values())
"""
    tests = """import unittest
from api import Board
class Public(unittest.TestCase):
    def test_display(self):
        b = Board()
        b.add("BOX")
        self.assertEqual(b.labels(), ["BOX"])

    def test_trim(self):
        b = Board()
        b.add(" Tag ")
        self.assertEqual(b.labels(), ["Tag"])

    def test_missing(self):
        b = Board()
        with self.assertRaises(KeyError) as error:
            b.remove(" Missing ")
        self.assertEqual(error.exception.args, ("Missing",))
        self.assertEqual(b.labels(), [])
"""
    write(root, {"api.py": source, "test_api.py": tests})
    failure = ('test_display (test_api.Public.test_display) ... ok\n'
               '  File "/work/test_api.py", line 12, in test_trim\n'
               "AssertionError: [' Tag '] != ['Tag']")
    request = dict(kind="repair", target="api.py", caller="test_api.py", sample=failure)
    with session(binary, root) as (call, send, _):
        compact = call("probe", **request)
        full = call("probe", **request, full=True)
        check([row["symbol"] for row in compact["candidates"][:2]] == ["Board.labels", "Board.add"], compact)
        check(any(row["symbol"] == "Board.key" for row in full["candidates"]), full)
        check(len(json.dumps(compact)) < len(json.dumps(full)) and
              compact["expected_hash"] == full["expected_hash"], compact)
        proposal = """def add(self, label):
    key = self.key(label)
    self.items[key] = key
    if len(self.items) > 5:
        raise ValueError("full")"""
        raw = send("tools/call", dict(name="probe", arguments=dict(request, symbol="Board.add",
                                                                    replacement=proposal)))
        preview = raw["structuredContent"]
        risks = {row["kind"]: row for row in preview["regression_risks"]}
        check({"boundary", "mutation_order", "stored_key"} <= risks.keys(), preview)
        check(risks["stored_key"]["recheck"]["case"] == "Public.test_display"
              and "Public.test_display" in raw["content"][0]["text"], raw)
        removal = """def remove(self, label):
    key = self.key(label)
    if key not in self.items:
        raise KeyError(key)
    return self.items.pop(key)"""
        result = call("probe", **dict(request, sample='File "test_api.py", line 18, in test_missing',
                                      symbol="Board.remove", replacement=removal, full=True))
        concerns = {c["concern"] for c in result["contracts"] if c["case"] == "Public.test_missing"}
        check({"exception", "exception_payload", "post_failure"} <= concerns, result)
        check(result["candidates"][0]["symbol"] == "Board.remove" and
              result["regression_risks"][0]["recheck"]["line"] == 18, result)
        check((root/"api.py").read_bytes() == source.encode(), result)


def coordinated_repair(binary, root):
    api = ("from limits import decorate\n\n"
           "def normalize(count):\n    return count + 1\n\n"
           "def total(count):\n    if count < 0:\n        raise TypeError('negative count')\n"
           "    if count == 0:\n        return 0\n"
           "    return decorate(normalize(count))\n").replace("\n", "\r\n")
    limits = "def decorate(count):\n    return count // 2\n"
    tests = ("import unittest\nfrom api import total\n"
             "class Public(unittest.TestCase):\n"
             "    def test_zero(self):\n        self.assertEqual(total(0), 0)\n"
             "    def test_typical(self):\n        self.assertEqual(total(2), 4)\n"
             "    def test_negative(self):\n"
             "        with self.assertRaisesRegex(ValueError, '^negative count$'):\n"
             "            total(-1)\n")
    write(root, {"api.py": api, "limits.py": limits, "tests/test_price.py": tests})
    argv = "python -m unittest discover -s tests".split()
    with session(binary, root) as (call, _, __):
        call("begin_task", title="Repair coordinated pricing", scope=["api.py", "limits.py", "tests/test_price.py"])
        observed = call("run_smart", argv=argv, full=True)
        info = call("probe", kind="repair", target="api.py", caller="tests/test_price.py",
                    sample=observed["stderr_preview"])
        flow = next(row for row in info["dependencies"] if row["symbol"] == "total")
        check([row["symbol"] for row in flow["calls"]] == ["normalize"], flow)
        check(any(row["kind"] == "condition" and "count < 0" in row["source"] for row in flow["flow"]), flow)
        check(any(row["kind"] == "exception" and "total(-1)" in row["source"]
                  for row in info["contracts"]), info)
        check(any(row["case"] == "Public.test_zero" and not row["in_traceback"]
                  for row in info["contracts"]), info)
        primary = dict(path="api.py", symbol="total", expected_hash=info["expected_hash"])
        normalize = dict(primary, symbol="normalize", replace="def normalize(count):\n    return count")
        other = dict(path="limits.py", symbol="decorate",
                     expected_hash=call("inspect", path="limits.py")["expected_hash"],
                     replace="def decorate(count):\n    return count * 2")
        bad = call("patch_exact", **primary, evaluate=True, run=argv,
                   replace="def total(count):\n    if count < 0:\n        raise ValueError('negative count')\n    return 4")
        check(bad["status"] == "REJECTED" and not bad["evaluation"]["retained"]
              and len(bad["evaluation"]["fixed"]) == 2 and len(bad["evaluation"]["regressed"]) == 1, bad)
        changed = ("def total(count):\n    if count < 0:\n        raise ValueError('negative count')\n"
                   "    return decorate(normalize(count))")
        call("patch_exact", fail=True, **primary, replace=changed, also=[normalize, dict(other, expected_hash="0"*64)])
        call("patch_exact", fail=True, **primary, replace=changed, also=[dict(primary, replace=changed)])
        downgrade = call("patch_exact", **primary, evaluate=True, run=argv,
                         replace="def total(count):\n    if count < 0:\n        raise ValueError('negative count')\n"
                                 "    if count > 0:\n        raise TypeError('invalid amount')\n    return 0")
        check(downgrade["evaluation"]["candidate_failures"] == 1 and
              len(downgrade["evaluation"]["regressed"]) == 1 and not downgrade["evaluation"]["retained"], downgrade)
        call("patch_exact", fail=True, **primary, evaluate=True, replace=changed)
        check((root/"api.py").read_bytes() == api.encode() and (root/"limits.py").read_bytes() == limits.encode(),
              "Rejected repairs changed a file")
        fixed = call("patch_exact", **primary, replace=changed, also=[normalize, other],
                     evaluate=True, run=argv, verify=True)
        check(fixed["evaluation"]["retained"] and not fixed["evaluation"]["gate_evidence"]
              and len(fixed["evaluation"]["fixed"]) == 2 and fixed["run"]["command_status"] == "PASS", fixed)
        final = (root/"api.py").read_bytes()
        check(final.count(b"\n") == final.count(b"\r\n") and b"return count\r\n" in final, final)
        check((root/"limits.py").read_text() == other["replace"] + "\n", fixed)


def recovery(binary, root):
    write(root, {"tests/test_api.py": "import nonexistent_example_module\n"})
    with session(binary, root) as (call, _, __):
        cmd = "python -m unittest discover -s tests".split()
        call("begin_task", title="repair", scope=["tests/test_api.py"])
        diagnostic = call("diagnose", command=cmd, stderr="AssertionError: cascading\n" + "noise\n"*20
                          + "ModuleNotFoundError: missing dependency")
        check(diagnostic["primary"]["kind"] == "missing_dependency", diagnostic)
        for message, expected in [("EADDRINUSE: port 10000", "port_in_use"),
                                  ("FileNotFoundError: no such file or directory", "missing_file"),
                                  ("error CS1002: ; expected", "syntax"),
                                  ("failed to parse manifest", "configuration")]:
            diag = call("diagnose", command=cmd, stderr="AssertionError: downstream\n" + message)
            check(diag["primary"]["kind"] == expected, diag)
        err = call("probe", kind="review", target="missing.py", fail=True)
        check(all(err.get(k) for k in ["status","code","message","next"]), err)
        for count in range(1, 4):
            data = call("run_smart", argv=cmd)
            if count >= 2:
                check(data["recovery"]["retry_unchanged"] is False, data)
            check(data["recovery"]["kind"] == "missing_dependency"
                  and data["recovery"].get("repeat", 1) == count, data)
        write(root, {"tests/test_api.py": "import nonexistent_example_module\nx=1\n"})
        # An unrelated edit below the failing import leaves the same root cause.
        unchanged = call("run_smart", argv=cmd)["recovery"]
        check(unchanged.get("repeat") == 4 and not unchanged["retry_unchanged"], unchanged)
        write(root, {"tests/test_api.py": "import a_different_unavailable_module\n"})
        changed = call("run_smart", argv=cmd)["recovery"]
        check("repeat" not in changed and changed["kind"] == "missing_dependency", changed)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    results = {}
    for test in [reviews, contracts, dependencies, layout, recovery, guidance, focused_repair,
                 repair_preview, coordinated_repair]:
        with tempfile.TemporaryDirectory() as folder:
            test(args.binary.resolve(), Path(folder))
            results[test.__name__] = "PASS"
            print(test.__name__, "PASS", flush=True)
    args.out.write_text(json.dumps(dict(binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                                       checks=results), indent=2) + "\n", encoding="utf8")
