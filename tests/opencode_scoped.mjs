import {test} from "node:test"
import assert from "node:assert/strict"
import {mkdtemp,rm,writeFile,mkdir,symlink} from "node:fs/promises"
import {tmpdir} from "node:os"
import {join} from "node:path"
import {setupScoped,failureTrace,waitForScopedTools} from "../install/opencode-v2/scoped.js"
import {graphCache,impact} from "../install/opencode-v2/impact.js"
import {suggest} from "../install/opencode-v2/suggestions.js"
import {orderedEdits} from "../install/opencode-v2/ordered.js"

const edit={symbol:"C.take",line:4,body:"x = 1"}
const intent=["A rejected call leaves the counter intact"]
const pass={status:"PASS",outcome:"tests_passed",test_discovered:1,test_skipped:0,test_failed:0,test_passed:1,network_isolated:true}

test("prompt readiness waits for the complete scoped tool set without adding permissions",async()=>{
  const required=["slopgate_inspect","slopgate_probe","slopgate_patch_exact","slopgate_run_smart","patch_lines"]
  let reads=0, waits=0
  await waitForScopedTools(async()=>{reads++;return (reads<3?required.slice(0,-1):required).map(id=>({id}))},true,
    {attempts:4,pause:async()=>{waits++}})
  assert.equal(reads,3)
  assert.equal(waits,2)
  await assert.rejects(waitForScopedTools(async()=>required.filter(id=>id!=="slopgate_run_smart").map(id=>({id})),true,
    {attempts:2,pause:async()=>{}}),/requires SlopGate/)
  await waitForScopedTools(async()=>required.filter(id=>id!=="slopgate_run_smart").map(id=>({id})),false,
    {attempts:1,pause:async()=>{}})
})

async function project({verify,config={},stale=false,run,approved,overlap=false,branch=false,notes,pages,observe,native=!!pages,stageResult,directory,related,versions=false}={}){
  const calls=[],tools={},hooks={}
  let version=1
  const server=["inspect","probe","patch_exact","run_smart"].map(name=>({
    id:"slopgate_"+name,input:native?{properties:{versions_only:versions?{type:"boolean"}:undefined,call_graph:{type:"boolean"},also:related?{maxItems:2}:undefined,scoped:{properties:{stage:{}}}}}:undefined,async execute(input){
      calls.push({name,input})
      const target=input.path==="src/code.py"
      if(name==="inspect"&&input.versions_only)return {output:{path:input.path,expected_hash:String(version),redacted:false,
        related:related(input.also)}}
      if(name==="inspect"&&target&&branch)return {output:{
        path:input.path,expected_hash:String(version),
        text:"def cost(x, active):\n    if active:\n        return x + 1\n    return x",
        functions:["cost"],body_ranges:[{symbol:"cost",line:2,end:4}]
      }}
      if(name==="inspect")return {output:{
        path:input.path,expected_hash:target?String(version):"fixed",text:target?
          "# version "+version+"\nclass C:\n    def take(self):\n        x = 0\n        return x\n    def put(self):\n        pass":"caller",
        functions:["C.take","C.put","C.put.inner"],
        approved_python_suite:approved,
        body_ranges:[{symbol:"C.take",line:4,end:5},{symbol:"C.put",line:7,end:7},
          ...(overlap?[{symbol:"C.take.inner",line:5,end:5}]:[])],
        ...(input.call_graph?{call_graph:{edges:[]}}:{}),...pages?.[input.path],
        ...(input.also?{related:related(input.also)}:{})
      }}
      if(name==="probe"&&notes)return {output:{expected_hash:String(version),...notes}}
      if(name==="probe")return {output:{expected_hash:String(version),contracts:[
        {reported_pass:true,case:"test_ok",line:8,source:"assert x is None",symbols:["C.take"]}]}}
      if(name==="run_smart")return {output:run?.(input)??{status:"PASS",outcome:"command_passed"}}
      if(stale)return {output:{code:"hash_conflict",message:"Source changed"}}
      const result=stageResult?.(input)
      if(result)return {output:result}
      return {output:{after_hash:String(++version),staged:!!input.scoped?.stage}}
    }
  }))
  const ctx={location:{directory},tool:{
    hook:(key,f)=>hooks[key]=f,
    list:()=>server,
    transform:f=>f({get:id=>server.find(t=>t.id===id),add:t=>tools[t.id]=t})
  },session:{hook:(key,f)=>hooks[key]=f}}
  await setupScoped(ctx,{target:"src/code.py",caller:"tests/check.py",contract:"API.md",...config},{verify,observe})
  async function step(agent="build",id="1"){
    const e={agent,sessionID:id,system:[],tools:{read:{},...tools,...Object.fromEntries(server.map(t=>[t.id,t]))}}
    await hooks.context(e)
    return e
  }
  async function invoke(name,args={},id="1",agent="build"){
    const r=await tools[name].execute(args,{sessionID:id,agent})
    return r.content[0].text
  }
  const submit=edits=>invoke("patch_lines",{edits,invariants_to_preserve:intent})
  const writes=()=>calls.filter(x=>x.name==="patch_exact").map(x=>x.input)
  return {step,calls,submit,invoke,writes,before:hooks["execute.before"]}
}

const publicArgv=["python","-m","unittest"]

test("automatic known-file repairs skip navigation and group fresh version checks without source",async()=>{
  const config={stage:true,autoRepair:true,publicArgv}
  const p=await project({config,native:true,versions:true,run:()=>pass,related:names=>names.map(path=>({path,expected_hash:"fixed",redacted:false}))})
  const step=await p.step()
  assert.equal(p.calls.some(c=>c.name==="probe"),false)
  assert.deepEqual(p.calls.map(c=>c.name),["inspect","inspect","inspect"])
  assert.equal(step.tools.read,undefined)
  assert.doesNotMatch(step.system[0].text,/Static hints/)
  assert.match(await p.invoke("patch_lines",{method:"C.put",body:"return 42"}),/Public checks passed/)
  assert.ok(p.calls.some(c=>c.input.versions_only&&c.input.also?.length===2))
  const q=await project({config:{...config,navigation:true},native:true,run:()=>pass})
  await q.step()
  assert.equal(q.calls.filter(c=>c.name==="probe").length,1)
})

test("a rejected change is reusable only by its current ID and must pass a fresh combined stage",async()=>{
  const config={stage:true,autoRepair:true,publicArgv}
  const p=await project({config,native:true,run:()=>pass,stageResult:input=>
    input.scoped.edits.length===1?{status:"REJECTED",evaluation:{improved:false,reproduced:true,
      remaining:["test_chain"],failure:"AssertionError: test_chain"}}:undefined})
  await p.step()
  const first=await p.invoke("patch_lines",{method:"C.put",body:"return 2"})
  assert.match(first,/retryFrom.*1.*C.put/)
  const next={method:"C.take",body:"return self.put()",reason:"Both methods must agree on the result"}
  assert.match(await p.invoke("patch_lines",{...next,retryFrom:9}),/current rejected/)
  assert.equal(p.writes().length,1)
  assert.match(await p.invoke("patch_lines",{...next,retryFrom:1}),/Public checks passed/)
  assert.deepEqual(p.writes()[1].scoped.edits.map(e=>e.symbol),["C.take","C.put"])
  assert.match((await p.step()).system[0].text,/saved and the configured checks passed/)
})

test("ambiguous named linked edits get an exact retry without silently widening the write",async()=>{
  const p=await project({config:{stage:true,autoRepair:true,publicArgv},native:true,run:()=>pass})
  await p.step()
  const input={method:"C.put",body:"return 2",also:[{method:"C.take",line:4,body:"return self.put()"}]}
  assert.match(await p.invoke("patch_lines",input),/C.take.*remove line.*4.*5/i)
  assert.equal(p.writes().length,0)
  delete input.also[0].line
  assert.match(await p.invoke("patch_lines",{...input,reason:"Apply the linked changes together"}),/Public checks passed/)
})

test("linked changes are staged as one bounded transaction with normal scope checks",async()=>{
  const config={stage:true,stepwise:true,linkedEdits:true,publicArgv,symbols:["C.take","C.put"]}
  const p=await project({native:true,config,run:()=>pass})
  const tools=(await p.step()).tools
  assert.equal(tools.patch_lines.input.properties.also.maxItems,5)
  const primary={line:4,body:"x = 2"}
  let invalid=0
  for(const also of [
    [{line:4,body:"x = 3"}],
    [{line:1,body:"x = 1"}],
    [{line:7,body:"pass",stage:true}],
    Array(6).fill(primary),
  ]){
    const id="invalid"+(++invalid)
    await p.step("build",id)
    assert.match(await p.invoke("patch_lines",{...primary,also},id),/Repair error/)
  }
  assert.equal(p.writes().length,0)
  assert.match(await p.invoke("patch_lines",{...primary,also:[{line:7,body:"return 2"}]}),/Public checks passed/)
  assert.equal(p.writes().length,1)
  const {edits,stage}=p.writes()[0].scoped
  assert.deepEqual(edits.map(e=>e.symbol),["C.take","C.put"])
  assert.deepEqual(stage.argv,publicArgv)
})

test("linked edits still need approval for a whole multiline method",async()=>{
  const p=await project({native:true,config:{stage:true,stepwise:true,linkedEdits:true,publicArgv},run:()=>pass})
  await p.step()
  const result=await p.invoke("patch_lines",{line:4,end:5,body:"return 0",also:[{line:7,body:"return 1"}]})
  assert.match(result,/approve_large_refactor/)
  assert.equal(p.writes().length,0)
  await p.step()
  await p.invoke("approve_large_refactor",{reason:"The reader and writer must agree on the new representation."})
  assert.equal(p.writes().length,1)
  assert.equal(p.writes()[0].scoped.edits.length,2)
})

test("a linked edit cannot leave executable statements behind an unconditional exit",async()=>{
  const p=await project({native:true,config:{stage:true,stepwise:true,linkedEdits:true,publicArgv},run:()=>pass})
  await p.step()
  const result=await p.invoke("patch_lines",{line:7,body:"return 1",
    also:[{line:4,body:"x = 1\nx += 2\nreturn x"}]})
  assert.match(result,/line 5 unreachable.*end/)
  assert.equal(p.writes().length,0)
  assert.match(await p.invoke("patch_lines",{line:4,body:"if True:\n    return 1"}),/Public checks passed/)
})

test("linked edits strip only a common source prefix and keep nesting",async()=>{
  const p=await project({native:true,config:{stage:true,stepwise:true,linkedEdits:true,publicArgv},run:()=>pass})
  await p.step()
  const bad=["        if ok:\n    x = 3",'        x = """\n        two\n        """']
  for(const body of bad)assert.match(await p.invoke("patch_lines",{line:4,body}),/unindented/)
  assert.equal(p.writes().length,0)
  const result=await p.invoke("patch_lines",{line:4,body:"        x = 3",
    also:[{line:7,body:"        if True:\n            return 3"}]})
  assert.match(result,/Public checks passed/)
  assert.deepEqual(p.writes()[0].scoped.edits.map(e=>e.body),["x = 3","if True:\n    return 3"])
})

test("linked blocks can have a trimmed first line and absolute subsequent indentation",async()=>{
  const p=await project({native:true,config:{stage:true,stepwise:true,linkedEdits:true,publicArgv},run:()=>pass})
  await p.step()
  const result=await p.invoke("patch_lines",{
    line:4,body:"x = 1\n        if x:\n            x = 2",
    also:[{line:7,body:"if True:\n            return 3\n        return 4"}]})
  assert.match(result,/Public checks passed/)
  assert.deepEqual(p.writes()[0].scoped.edits.map(e=>e.body),["x = 1\nif x:\n    x = 2","if True:\n    return 3\nreturn 4"])
})

test("a trimmed standalone call and absolute following line retain their intended indentation",async()=>{
  const p=await project({native:true,config:{stage:true,autoRepair:true,publicArgv},run:()=>pass})
  await p.step()
  const result=await p.invoke("patch_lines",{method:"C.put",
    body:"self.rows.append((slip.key, slip.value))\n        return len(self.rows)",
    reason:"Return the position after recording the slip"})
  assert.match(result,/Public checks passed/)
  assert.equal(p.writes()[0].scoped.edits[0].body,
    "self.rows.append((slip.key, slip.value))\nreturn len(self.rows)")
})

test("call normalization does not rewrite multiline continuations or strings",async()=>{
  for(const body of ["self.run(\n        value)","self.run('value')\n        return 1",
                     "self.run([1, 2])\n        return 1"]){
    const p=await project({native:true,config:{stage:true,autoRepair:true,publicArgv},run:()=>pass})
    await p.step()
    await p.invoke("patch_lines",{method:"C.put",body,reason:"Replace the complete body carefully"})
    assert.equal(p.writes()[0].scoped.edits[0].body,body)
  }
})

test("optional OpenCode reader rejects directories, other files, links and ambiguous input",async t=>{
  const directory=await mkdtemp(join(tmpdir(),"scoped-read-"))
  t.after(()=>rm(directory,{recursive:true,force:true}))
  await writeFile(join(directory,"API.md"),"contract")
  await mkdir(join(directory,"other"))
  await writeFile(join(directory,"other","code.py"),"hidden")
  await symlink(join(directory,"other"),join(directory,"src"),"junction")
  const p=await project({directory,config:{nativeRead:true}})
  assert.ok((await p.step()).tools.read)
  const read=input=>p.before({tool:"read",input})
  await read({path:"API.md"})
  await read({filePath:join(directory,"API.md")})
  for(const path of [".","other/code.py","../API.md","src/code.py"])
    await assert.rejects(read({path}),/named task files/)
  await assert.rejects(read({path:"API.md",filePath:"private"}),/one scoped file/)
  assert.equal((await (await project()).step()).tools.read,undefined)
  const auto=await project({directory,native:true,config:{stage:true,autoRepair:true,nativeRead:true,publicArgv}})
  assert.equal((await auto.step()).tools.read,undefined)
  await auto.invoke("patch_lines",{method:"unknown",body:"return 1"})
  assert.ok((await auto.step()).tools.read)
  assert.equal(p.writes().length,0)
})

test("guest feedback uses the failing assertion and keeps the last retained objective",async()=>{
  const p=await project({config:{stage:true,stepwise:true,publicArgv,symbols:["C.take","C.put"]},
    pages:{"tests/check.py":{text:"def test_value():\n    c.put()\n    assert c.take() == 2\ndef test_other():\n    c.put()",
      body_ranges:[{symbol:"test_value",line:2,end:3},{symbol:"test_other",line:5,end:5}]}},
    run:()=>({status:"FAIL",outcome:"assertion_failure",stderr_preview:
      "Traceback (most recent call last):\n  host.py\nAssertionError: Public failure test_value | expected 2, actual 0 | Call C.take at test line 3"}),
    stageResult:()=>({status:"REJECTED",evaluation:{improved:false,reproduced:true,remaining:["test_other"],failure:"AssertionError: test_other"}})})
  const initial=(await p.step()).system[0].text
  assert.match(initial,/Start with C.take/)
  assert.match(initial,/expected 2, actual 0/)
  assert.doesNotMatch(initial,/host\.py/)
  await p.invoke("patch_lines",{line:4,body:"x = 3"})
  const retry=(await p.step()).system[0].text
  assert.match(retry,/Start with C.take/)
  assert.match(retry,/Discarded/)
  assert.doesNotMatch(retry,/Unsaved improvements/)
})

test("a generated failure can identify a scoped collection method from a public caller",async()=>{
  const config={autoRepair:true,stage:true,behaviorModule:"check_behavior",publicArgv:[...publicArgv,"check_behavior"]}
  const pages={
    "src/code.py":{text:"class Queue:\n    def __init__(self):\n        self.items = []\n    def names(self):\n        return tuple(sorted(k for k, v in self.items))",
      functions:["Queue.__init__","Queue.names"],body_ranges:[{symbol:"Queue.__init__",line:3,end:3},{symbol:"Queue.names",line:5,end:5}]},
    "API.md":{text:"Return names in insertion order."},
    "tests/check.py":{text:"q = Queue()\nassert q.names() == ()",body_ranges:[]}
  }
  for(const method of ["Queue.names","Other.names","Queue.__init__"]){
    const p=await project({config,pages,run:()=>({status:"FAIL",outcome:"assertion_failure",
      stderr_preview:"AssertionError: Public failure test_path_021 | unexpected order | Call "+method+" at test line 146"})})
    assert.equal(!!(await p.step()).tools.apply_suggestion,method==="Queue.names")
    assert.equal(p.writes().length,0)
  }
})

test("ordered proposal is bounded by owner, insertion contract, storage and scope",()=>{
  const rows=[
    "        self.items = []","        if self.items:",
    "            self.items.sort(key=lambda p: p[0], reverse=True)",
    "            return self.items.pop()[1]",
    "        return list(sorted(name for cost, name in self.items))"]
  const ranges=new Map([["Heap.__init__",1,1],["Heap.remove",2,4],["Heap.names",5,5]].map(
    ([symbol,line,end])=>[symbol,{symbol,line,end}]))
  const focus={method:"Heap.names"}
  const doc="Preserve insertion order. Remove the lowest cost, earliest first on ties."
  const edits=orderedEdits(rows,ranges,doc,focus)
  assert.deepEqual(edits,[{line:3,end:4,body:"return self.items.pop(min(range(len(self.items)), key=lambda i: self.items[i][0]))[1]"},
    {line:5,body:"return list(name for cost, name in self.items)"}])
  assert.equal(orderedEdits(rows,ranges,"Alphabetize results.",focus),undefined)
  assert.equal(orderedEdits(rows,ranges,doc,{method:"Other.names"}),undefined)
  assert.equal(orderedEdits(["        self.other = []",...rows.slice(1)],ranges,doc,focus),undefined)
})

test("evaluate small nested pure expressions without running caller code or mutating lists",()=>{
  const find=(body,cases)=>suggest(["def metric(data):","    return "+body],
    {symbol:"metric",line:2,end:2},cases.map(([a,b])=>"self.assertEqual(metric("+a+"), "+b+")").join("\n"))
  const cases=[["[5,1,4]","[1,4,5]"],["[2,7,3]","[2,3,7]"]]
  assert.deepEqual(find("data[::-1]",cases),[{line:2,body:"return sorted(data)"}])
  assert.equal(find("data.sort()",cases),undefined)
  assert.equal(find("sorted(data, key=exec)",cases),undefined)
  assert.deepEqual(find("min(abs(data), 4)",[["-8","8"],["2","4"],["0","4"]]),
    [{line:2,body:"return max(abs(data), 4)"}])
  assert.equal(find("abs(data)",[["-9","9"],["4","4"]]),undefined)
})
const focusedArgv=[...publicArgv,"tests.check.test_read"]
const exampleConfig={traceExamples:true,publicArgv,symbols:["cost"]}
const sample=(hash,actual=25,other=16)=>"SLOPGATE_EXAMPLES "+JSON.stringify({
  hash,symbol:"cost",count:3,rows:[
    {args:[20,true],line:3,path:[2,3],actual,expected:15},
    {args:[21,true],line:3,path:[2,3],actual:actual===15?other:26,expected:other},
    {args:[20,false],line:4,path:[2,4],actual:20,expected:20}
  ]})
const baseline={status:"FAIL",outcome:"assertion_failure",stdout_preview:sample("1")}

test("executed branches and contrasting expected outputs reject constants before a write",async()=>{
  let runs=0
  const p=await project({branch:true,config:exampleConfig,
    run:()=>++runs===1?baseline:{...pass,stdout_preview:sample("2",15)}})
  const text=(await p.step()).system[0].text
  assert.match(text,/Executed lines 2 -> 3.*Returned at line 3.*cost\(21, True\).*16.*Passing return at line 4/)
  await p.step()
  assert.equal(runs,1)
  for(const body of ["return 15","return (0xf) # copied"]){
    assert.match(await p.invoke("patch_lines",{line:3,body}),/Constant return rejected.*cost\(21, True\).*16/)
    assert.equal(p.writes().length,0)
  }
  assert.match(await p.invoke("patch_lines",{line:3,body:"return x - 5"}),/Public checks passed/)
  assert.equal(runs,2)
  assert.equal(p.writes().length,1)
})

test("a legitimate fixed result survives and a passing baseline cannot verify a later version",async()=>{
  let runs=0
  const p=await project({branch:true,config:exampleConfig,
    run:()=>({...pass,stdout_preview:sample(String(++runs),15,15)})})
  assert.ok((await p.step()).tools.patch_lines)
  assert.match(await p.invoke("patch_lines",{line:3,body:"return 15"}),/Public checks passed/)
  assert.equal(runs,2)
})

test("the observed return takes priority over an unexecuted branch or a block header",async()=>{
  const p=await project({branch:true,config:exampleConfig,run:()=>baseline})
  await p.step()
  for(const line of [2,4])
    assert.match(await p.invoke("patch_lines",{line,body:"return x - 5"}),/returned at line 3/)
  assert.equal(p.writes().length,0)
})

test("example candidates are advice and never retarget writes automatically",async()=>{
  const raw=sample("1").replace('{"hash"', '{"candidate":"return x - 5","hash"')
  const p=await project({branch:true,config:exampleConfig,run:()=>({...baseline,stdout_preview:raw})})
  const proposal='{"line":3,"body":"return x - 5"}'
  assert.ok((await p.step()).system[0].text.includes(proposal))
  for(const request of [{line:2,body:"return x - 5"},{line:3,body:"return 15"},{line:3,body:"return x + 1"}]){
    assert.ok((await p.invoke("patch_lines",request)).includes(proposal))
    assert.equal(p.writes().length,0)
  }
})

test("bad traces, missing project approval and missing isolation fail before editing",async()=>{
  for(const raw of ["",sample("stale"),sample("1").replace('"line":3','"line":17'),sample("1")+"\n"+sample("1")]){
    const p=await project({branch:true,config:exampleConfig,run:()=>({...baseline,stdout_preview:raw})})
    await assert.rejects(p.step(),/example trace/)
    assert.equal(p.writes().length,0)
  }
  const missing=await project({config:{traceExamples:true}})
  await assert.rejects(missing.step(),/trusted public suite/)
  const isolated=await project({branch:true,config:{...exampleConfig,requireIsolation:true},run:()=>baseline})
  await assert.rejects(isolated.step(),/isolation/)
  assert.ok(isolated.calls.find(c=>c.name==="run_smart").input.require_isolation)
})

test("a stale, missing or contradictory trace cannot verify a public pass",async()=>{
  for(const raw of ["",sample("1",15),sample("2",25),sample("2",15).replace('"count":3','"count":4')]){
    let runs=0
    const p=await project({branch:true,config:exampleConfig,
      run:()=>++runs===1?baseline:{...pass,stdout_preview:raw}})
    await p.step()
    assert.match(await p.invoke("patch_lines",{line:3,body:"return x - 5"}),/Verification unavailable/)
    assert.deepEqual(Object.keys((await p.step()).tools),["verify_patch"])
  }
})
function viaHelper(){
  const pages={
    "tests/check.py":{functions:["test_read","test_write"],call_graph:{edges:[
      {from:"test_read",line:9,to:"src.bridge.read"},
      {from:"test_write",line:15,to:"src.code.C.put"}
    ]}},
    "src/bridge.py":{text:"private helper source",functions:["read"],call_graph:{edges:[
      {from:"read",line:4,to:"src.code.C.take"}
    ]}}
  }
  return {pages,notes:{},config:{publicArgv,graphFiles:["src/bridge.py"],focusedChecks:[
    {case:"test_write",argv:[...publicArgv,"tests.check.test_write"]},
    {case:"test_read",argv:focusedArgv}
  ]}}
}

test("a helper path selects only the edited symbol's check and still runs the full suite",async()=>{
  const seen=[]
  const p=await project({...viaHelper(),observe:(kind,v)=>{if(kind==="impact")seen.push(v)},
    run:({argv})=>argv.length===4?pass:{...pass,status:"FAIL",stderr_preview:"AssertionError: regression"}})
  const text=(await p.step()).system[0].text
  assert.match(text,/Caller test_read L9 -> src.bridge.read -> C.take/)
  assert.doesNotMatch(text,/private helper source/)
  assert.match(await p.submit([edit]),/public verification failed/)
  assert.deepEqual(seen,[{symbols:["C.take"],cases:["test_read"],focused:"test_read"}])
  assert.deepEqual(p.calls.filter(c=>c.name==="run_smart").map(c=>c.input.argv),[focusedArgv,publicArgv])
  assert.equal(p.calls.filter(c=>c.input.path==="src/bridge.py"&&c.input.call_graph).length,1)
  assert.ok(p.writes().every(w=>w.path==="src/code.py"))
})

test("failed focused checks stop early and retries keep isolation for all three suites",async()=>{
  const fixture=viaHelper()
  fixture.config.propertyArgv=["python","-m","unittest","generated"]
  let runs=0
  const p=await project({...fixture,run:()=>++runs===1?{...pass,status:"FAIL",stderr_preview:"AssertionError: wrong"}:pass})
  await p.step()
  assert.match(await p.submit([edit]),/focused verification failed/)
  assert.equal(runs,1)
  assert.match(await p.submit([{...edit,body:"x = 2"}]),/Public and generated checks passed/)
  const cmds=p.calls.filter(c=>c.name==="run_smart")
  assert.deepEqual(cmds.map(c=>c.input.argv),[focusedArgv,focusedArgv,publicArgv,fixture.config.propertyArgv])
  assert.ok(cmds.every(c=>c.input.require_isolation))
})

test("changed helper evidence invalidates the focused result before public verification",async()=>{
  const fixture=viaHelper()
  const p=await project({...fixture,run:()=>{
    fixture.pages["src/bridge.py"].expected_hash="changed"
    return pass
  }})
  await p.step()
  assert.match(await p.submit([edit]),/bridge.py changed outside/)
  assert.equal(p.calls.filter(c=>c.name==="run_smart").length,1)
  assert.deepEqual(Object.keys((await p.step()).tools),[])
})

test("stale helper evidence stops the write and version checks request a single line",async()=>{
  const fixture=viaHelper()
  const p=await project(fixture)
  await p.step()
  fixture.pages["src/bridge.py"].expected_hash="changed"
  assert.match(await p.submit([edit]),/bridge.py changed outside/)
  assert.equal(p.writes().length,0)
  assert.equal(p.calls.filter(c=>c.input.start===1&&c.input.end===1).length,4)
})

test("impact hints remain advisory without a verifier and a duplicate full command runs once",async()=>{
  const fixture=viaHelper()
  const advisory=await project({...fixture,config:{graphFiles:fixture.config.graphFiles}})
  await advisory.step()
  assert.match(await advisory.submit([edit]),/Report unverified.*\nPossibly affected checks: test_read/)
  assert.ok(!advisory.calls.some(c=>c.name==="run_smart"))
  fixture.config.focusedChecks[1].argv=publicArgv
  const p=await project({...fixture,run:()=>pass})
  await p.step()
  assert.match(await p.submit([edit]),/Public checks passed/)
  assert.equal(p.calls.filter(c=>c.name==="run_smart").length,1)
})

test("legacy probe contracts select a matching check, unmatched edits still run the public suite",async()=>{
  for(const symbol of ["C.take","C.put"]){
    const p=await project({notes:{contracts:[{case:"test_read",symbols:[symbol],line:4}]},
      config:{publicArgv,focusedChecks:[{case:"test_read",argv:focusedArgv}]},run:()=>pass})
    await p.step()
    assert.match(await p.submit([edit]),/Public checks passed/)
    assert.deepEqual(p.calls.filter(c=>c.name==="run_smart").map(c=>c.input.argv),
      symbol==="C.take"?[focusedArgv,publicArgv]:[publicArgv])
  }
})

test("legacy symbol probes select only an unambiguous test body in the specified caller",async()=>{
  for(const extra of [[],[{symbol:"test_read.inner",line:7,end:9}]]){
    const pages={"tests/check.py":{functions:["test_read","test_read.inner"],
      body_ranges:[{symbol:"test_read",line:4,end:11},...extra]}}
    const notes={symbol:"C.take",possible_callers:[{path:"tests/check.py",line:8},{path:"other.py",line:5}]}
    const p=await project({native:false,pages,notes,config:{publicArgv,
      focusedChecks:[{case:"test_read",argv:focusedArgv}]},run:()=>pass})
    await p.step()
    await p.submit([edit])
    assert.deepEqual(p.calls.filter(c=>c.name==="run_smart").map(c=>c.input.argv),
      extra.length?[publicArgv]:[focusedArgv,publicArgv])
  }
})

test("a stale repair caller, unsupported graph server and unsafe graph configuration stop early",async()=>{
  const p=await project({notes:{caller_hash:"changed"},config:{trace:"AssertionError"}})
  await assert.rejects(p.step(),/Caller changed/)
  const legacy=await project({config:{graphFiles:["bridge.py"]}})
  await assert.rejects(legacy.step(),/call_graph support/)
  assert.equal(legacy.calls.length,0)
  for(const config of [{graphFiles:["../outside.py"]},{graphFiles:["src/code.py"]},{hintBudget:100},
    {focusedChecks:[{case:"a",argv:[]}]},{focusedChecks:[{case:"a",argv:["test"]},{case:"a",argv:["test"]}]}]){
    await assert.rejects(project({config}))
  }
  const missing=await project({config:{focusedChecks:[{case:"test",argv:focusedArgv}]}})
  await assert.rejects(missing.step(),/require a public suite/)
})

test("one cached version per path, cycles, duplicate definitions and stale edges",()=>{
  const index=graphCache()
  const a=index("pkg/a.py",{functions:["get"],expected_hash:"a"})
  const b=index("pkg/b.py",{functions:["get","get"],expected_hash:"b"})
  const page={functions:["test_read"],expected_hash:"v1",call_graph:{edges:[
    {from:"test_read",line:4,to:"test.test_read"},{from:"test_read",line:5,to:"pkg.a.get"}
  ]}}
  const old=index("test.py",page)
  assert.equal(old,index("test.py",page))
  const routes=caller=>impact({},a,caller,[b]).select(new Set(["get"]))
  assert.deepEqual(routes(old)[0].path,["get"])
  const updated=index("test.py",{...page,expected_hash:"v2",call_graph:{edges:[{from:"test_read",line:4,to:"pkg.b.get"}]}})
  assert.notEqual(updated,old)
  assert.deepEqual(routes(updated),[])
})

test("automatic and explicit hint budgets protect failure and preservation context",async()=>{
  const notes={contracts:Array.from({length:10},(_,i)=>({case:"test_"+i,line:i+1,source:"x".repeat(220),
    symbols:["C.take"],at_failure:i===9,reported_pass:i===8}))}
  for(const [size,limit] of [[10,1200],[5000,680],[8100,360],[10,400]]){
    const p=await project({pages:{"API.md":{text:"d".repeat(size)}},notes,config:limit===400?{hintBudget:limit}:{}})
    const text=(await p.step()).system[0].text
    const hints=text.slice(text.indexOf("Static hints"),text.indexOf("\nsrc/code.py (current"))
    assert.ok(hints.length<=limit&&hints.length>=300)
    assert.match(hints,/\[partial\]/)
    assert.match(hints,/Failed test_9/)
    assert.match(hints,/Preserve test_8/)
  }
})

test("paths prioritize failing and preserved checks, prefer short routes and bound cycles",async()=>{
  const link=(symbol,...calls)=>({symbol,calls:calls.map(symbol=>({symbol}))})
  const check={case:"test_take",line:21,symbols:["front"],source:"assert front() == 1",at_failure:true}
  const notes={
    contracts:[...Array.from({length:10},(_,i)=>({case:"other"+i,line:i+1,symbols:["unrelated"],source:"assert y"})),
      check,check,{case:"test_empty",line:30,reported_pass:true,symbols:["front"],source:"assert front() == 0"}],
    dependencies:[link("front","loop","helper"),link("loop","front","helper"),link("helper","C.take")],
    behavior:{shared_state:[{field:"self.n",writers:["C.put"],observers:["C.take"]}]}
  }
  const p=await project({notes,config:{symbols:["C.take"],trace:"AssertionError"}})
  const text=(await p.step()).system[0].text
  assert.match(text,/Static hints/)
  assert.match(text,/Failed test_take L21 -> front -> helper -> C.take/)
  assert.match(text,/Preserve test_empty L30 -> front -> helper -> C.take/)
  assert.match(text,/Writes self.n in C.put.*Read by C.take/)
  assert.doesNotMatch(text,/helper calls C.take/)
  assert.match(text,/Static hints.*\[partial\]/)
  assert.equal(text.split("Failed test_take").length,2)
  assert.doesNotMatch(text,/front -> loop -> front/)
  assert.deepEqual(p.calls.map(c=>c.name),["inspect","inspect","inspect","probe"])
  assert.equal((await p.step()).system[0].text,text)
  assert.equal(p.calls.length,4)
})

test("symbol inspection links a possible caller to its callees and refuses stale callers",async()=>{
  const notes={symbol:"C.take",calls:[{line:5,callee:"self.read"}],
    possible_callers:[{path:"tests/check.py",line:9,example:"assert c.take()"}],
    scanned:[{path:"src/code.py",expected_hash:"1"},{path:"tests/check.py",expected_hash:"fixed"}]}
  const p=await project({notes})
  const text=(await p.step()).system[0].text
  assert.match(text,/Possible caller tests\/check.py:9 -> C.take/)
  assert.match(text,/C.take -> self.read.*L5/)
  assert.equal(p.calls.length,4)
  notes.scanned[1].expected_hash="stale"
  const changed=await project({notes})
  await assert.rejects(changed.step(),/Caller changed/)
  assert.equal(changed.writes().length,0)
})

test("ambiguous names and missing graph edges never invent a path to an editable symbol",async()=>{
  const p=await project({notes:{contracts:[{case:"test_other",line:2,symbols:["Other.take"],source:"assert other.take()"}],
    dependencies:[{symbol:"Other.take",calls:[{symbol:"take"}]}]},config:{symbols:["C.take"]}})
  const text=(await p.step()).system[0].text
  assert.doesNotMatch(text,/Other.take -> C.take/)
})

test("a path stops after three calls and caller or callee hints cannot change edit scope",async()=>{
  const dependencies=["front","one","two","three"].map((symbol,i)=>({
    symbol,calls:[{symbol:["one","two","three","C.take"][i]}]
  }))
  const p=await project({config:{symbols:["C.take"]},notes:{dependencies,contracts:[
    {case:"test_long",line:3,symbols:["front"],source:"assert front()"},
    {case:"test_short",line:4,symbols:["one"],source:"assert one()"}]}})
  const text=(await p.step()).system[0].text
  assert.match(text,/test_short L4 -> one -> two -> three -> C.take/)
  assert.doesNotMatch(text,/test_long L3 -> front ->/)
  assert.match(await p.invoke("patch_lines",{line:7,body:"return 1"}),/editable body/)
  assert.deepEqual(p.writes(),[])
})

test("single function exposes two required fields and verifies the trusted suite",async()=>{
  const approved=["python","-m","unittest","check_api"]
  const p=await project({config:{symbols:["C.take"]},approved,run:()=>pass})
  const e=await p.step()
  assert.deepEqual(e.tools.patch_lines.input.required,["line","body"])
  assert.match(await p.invoke("patch_lines",{line:5,body:"return 1"}),/checks passed/)
  assert.deepEqual(p.writes()[0].scoped.edits,[{symbol:"C.take",line:5,body:"return 1"}])
  assert.deepEqual(p.calls.filter(c=>c.name==="run_smart").map(c=>c.input.argv),[approved])
  assert.deepEqual(Object.keys((await p.step()).tools),[])
})

test("failed verification allows correction and keeps commands outside model control",async()=>{
  let count=0
  const p=await project({config:{symbols:["C.take"]},approved:["pytest"],run:()=>++count===1?
    {...pass,status:"FAIL",stderr_preview:"AssertionError: wrong result"}:pass})
  await p.step()
  assert.match(await p.invoke("patch_lines",{line:5,body:"return 3",argv:["python"]}),/Repair error/)
  assert.match(await p.invoke("patch_lines",{line:5,body:"return 1"}),/wrong result/)
  assert.match(await p.invoke("patch_lines",{line:5,body:"return 2"}),/checks passed/)
  assert.equal(count,2)
  assert.deepEqual(p.writes().map(w=>w.expected_hash),["1","2"])
})

test("inference refuses ambiguous or excluded lines, then accepts a corrected unique anchor",async()=>{
  const p=await project({config:{symbols:["C.take"]},overlap:true})
  await p.step()
  for(const line of [5,7]){
    const result=await p.invoke("patch_lines",{line,body:"return 2"})
    assert.match(result,/C.take 4\.\.5/)
  }
  assert.equal(p.writes().length,0)
  assert.match(await p.invoke("patch_lines",{line:4,body:"x = 2"}),/No tests run/)
})

test("batch inference is independent per edit and auto verification can be disabled",async()=>{
  const p=await project({config:{autoVerify:false},approved:["pytest"]})
  await p.step()
  assert.match(await p.submit([{line:4,body:"x = 2"},{line:7,body:"return 2"}]),/No tests run/)
  assert.deepEqual(p.writes()[0].scoped.edits.map(e=>e.symbol),["C.take","C.put"])
  assert.equal(p.calls.some(c=>c.name==="run_smart"),false)
})

test("a bare expression replacing return gets actionable feedback and a corrected retry",async()=>{
  const p=await project({config:{symbols:["C.take"]}})
  await p.step()
  const rejected=await p.invoke("patch_lines",{line:5,body:"x + 1"})
  assert.match(rejected,/including return/)
  assert.match(rejected,/5\| +return x/)
  assert.equal(p.writes().length,0)
  assert.match(await p.invoke("patch_lines",{line:5,body:"return x + 1"}),/No tests run/)
})

test("a rejected no-op can report one isolated baseline but cannot verify a save",async()=>{
  const p=await project({config:{symbols:["C.take"],requireIsolation:true},approved:["pytest"],
    run:()=>({status:"FAIL",outcome:"assertion_failure",stderr_preview:"AssertionError: 7 != 8"})})
  await p.step()
  const msg=await p.invoke("patch_lines",{line:5,body:"return x"})
  assert.match(msg,/change the expression/)
  assert.match(msg,/AssertionError: 7 != 8/)
  assert.ok((await p.step()).tools.patch_lines)
  await p.invoke("patch_lines",{line:4,body:"x = 0"})
  const runs=p.calls.filter(c=>c.name==="run_smart")
  assert.equal(runs.length,1)
  assert.equal(runs[0].input.require_isolation,true)
  assert.equal(p.writes().length,0)
})

test("a passing baseline never reports that a rejected edit was saved or verified",async()=>{
  const p=await project({config:{symbols:["C.take"]},approved:["pytest"],run:()=>pass})
  await p.step()
  assert.doesNotMatch(await p.invoke("patch_lines",{line:5,body:"return x"}),/checks passed|Saved/)
  assert.ok((await p.step()).tools.patch_lines)
  assert.equal(p.writes().length,0)
})

test("a block header gets branch-specific retries without retargeting the write",async()=>{
  const p=await project({branch:true,config:{symbols:["cost"]}})
  await p.step()
  const error=await p.invoke("patch_lines",{line:2,body:"return x - 1"})
  assert.match(error,/true.*"line":3.*false.*"line":4/)
  assert.equal(p.writes().length,0)
  assert.match(await p.invoke("patch_lines",{line:3,body:"return x - 1"}),/No tests run/)
  assert.deepEqual(p.writes()[0].scoped.edits,[{line:3,body:"return x - 1",symbol:"cost"}])
})

test("a partial range cannot silently duplicate the rest of a function",async()=>{
  const p=await project({branch:true,config:{symbols:["cost"]}})
  await p.step()
  const error=await p.invoke("patch_lines",{line:2,end:3,body:"if active:\n    return x + 1\nreturn x + 2"})
  assert.match(error,/duplicate.*"line":4,"body":"return x \+ 2"/)
  assert.equal(p.writes().length,0)
})

test("copying the unchanged body over a shorter span never appends the old tail",async()=>{
  const body="if active:\n    return x + 1\nreturn x"
  const p=await project({branch:true,config:{symbols:["cost"]}})
  await p.step()
  for(const request of [{line:2,body},{line:2,end:3,body}]){
    assert.match(await p.invoke("patch_lines",request),/duplicate.*different/i)
  }
  assert.equal(p.writes().length,0)
  const short=await project({config:{symbols:["C.take"]}})
  await short.step()
  assert.match(await short.invoke("patch_lines",{line:4,body:"x = 0\r\nreturn x"}),/duplicate.*different/i)
  assert.equal(short.writes().length,0)
})

test("a complete block edit still goes to the server when it keeps the following line intact",async()=>{
  const p=await project({branch:true,config:{symbols:["cost"]}})
  await p.step()
  assert.match(await p.invoke("patch_lines",{line:2,end:3,body:"if active:\n    return x + 2"}),/Changes saved/)
  assert.equal(p.writes().length,1)
})

test("one version per batch, passing caller context, retries refresh the source",async()=>{
  let count=0
  const p=await project({verify:async()=>++count===2?{passed:true}:{passed:false,failure:"assertion failed"}})
  const first=await p.step()
  assert.deepEqual(Object.keys(first.tools),["patch_lines"])
  assert.match(first.system[0].text,/Preserve test_ok L8 -> C.take assert x is None/)
  assert.match(first.system[0].text,/-\|    def take\(self\):\n4\|        x = 0/)
  const b={symbol:"C.put",line:7,body:"return 2"}
  assert.match(await p.submit([edit,b]),/assertion failed/)
  assert.match((await p.step()).system[0].text,/version 2/)
  assert.match(await p.submit([b,edit]),/Repeated/)
  assert.match(await p.submit([{...b,body:"return 3"}]),/checks passed/)
  assert.deepEqual(Object.keys((await p.step()).tools),[])
  const writes=p.writes()
  assert.deepEqual(writes.map(w=>w.expected_hash),["1","2"])
  assert.deepEqual(writes[0].scoped,{edits:[edit,b],invariants_to_preserve:intent})
  assert.ok(writes.every(x=>!x.replace&&x.path==="src/code.py"))
})

test("scope, version and session cannot be selected by the model",async()=>{
  await assert.rejects(project({config:{target:"../a.py"}}))
  const p=await project({stale:true})
  assert.equal((await p.step("plan")).tools.patch_lines,undefined)
  await p.step()
  await assert.rejects(p.invoke("patch_lines",{},"other"))
  await assert.rejects(p.invoke("patch_lines",{},"1","plan"))
  assert.match(await p.submit([{...edit,symbol:"C.put.inner"}]),/editable/)
  assert.match(await p.submit([edit]),/Source changed/)
  assert.equal(p.writes().length,1)
})

test("invalid ranges, bypasses and missing intent never reach the server",async()=>{
  for(const args of [
    {edits:[edit]}, {edits:[edit],invariants_to_preserve:["    "]},
    ...[{line:0},{line:3},{line:6},{line:undefined},{old:"*"},{end:6},{body:"def f(): pass"}]
      .map(fields=>({edits:[{...edit,...fields}],invariants_to_preserve:intent})),
    {edits:[edit,edit],invariants_to_preserve:intent},
    {edits:[edit],invariants_to_preserve:intent,refactor_reason:"bypass large edit"}
  ]){
    const p=await project()
    await p.step()
    assert.match(await p.invoke("patch_lines",args),/Repair error/)
    assert.deepEqual(p.writes(),[])
  }
})

test("an identical invalid anchor stops with a concrete recovery range",async()=>{
  const p=await project()
  await p.step()
  const bad=[{...edit,line:3}]
  assert.match(await p.submit(bad),/4\.\.5/)
  assert.match(await p.submit(bad),/Stopping/)
  assert.deepEqual(Object.keys((await p.step()).tools),[])
})

test("a Python syntax error in a linked edit identifies the submitted replacement after line shifts",async()=>{
  const p=await project({config:{stage:true,autoRepair:true,publicArgv},native:true,run:()=>pass,
    stageResult:()=>({code:"invalid",message:"Invalid Python at candidate line 8: Expected an indented block. Nothing was saved."})})
  await p.step()
  const result=await p.invoke("patch_lines",{line:4,body:"x = 1\nx += 1",also:[{line:7,body:"if x:"}]})
  assert.match(result,/candidate line 8/)
  assert.match(result,/C\.put.*original line 7/)
  assert.match(result,/if x:/)
  assert.doesNotMatch(result,/C\.take.*original line 4/)
  assert.equal(p.writes().length,1)
})

test("a Python syntax error outside submitted replacements is not attributed to an edit",async()=>{
  const p=await project({config:{stage:true,autoRepair:true,publicArgv},native:true,run:()=>pass,
    stageResult:()=>({code:"invalid",message:"Invalid Python at candidate line 20: invalid syntax. Nothing was saved."})})
  await p.step()
  const result=await p.invoke("patch_lines",{line:4,body:"x = 1"})
  assert.match(result,/candidate line 20/)
  assert.doesNotMatch(result,/Submitted replacement for/)
})

test("approval applies only the pending transaction including split whole-body edits",async()=>{
  for(const edits of [[{...edit,end:5}],[edit,{...edit,line:5,body:"return 1"}],
    [{...edit,body:"x += 1\n".repeat(30).trimEnd()}]]){
    const p=await project()
    await p.step()
    assert.match(await p.submit(edits),/approve_large_refactor/)
    assert.deepEqual(p.writes(),[])
    assert.ok((await p.step()).tools.approve_large_refactor)
    const reason="The two branches must share the same lock."
    assert.match(await p.invoke("approve_large_refactor",{reason}),/No tests run/)
    assert.deepEqual(p.writes()[0].scoped,{edits,invariants_to_preserve:intent,refactor_reason:reason})
    await assert.rejects(p.invoke("approve_large_refactor",{reason}))
  }
})

test("public success cannot override skipped, unisolated or failing generated checks",async()=>{
  for(const invalid of [{outcome:"command_passed"},{test_skipped:1},{network_isolated:false},
    {status:"FAIL",stderr_preview:"Traceback (most recent call last):\nAssertionError: stale state"}]){
    const config={publicArgv:["python","-m","unittest"],propertyArgv:["python","-m","unittest","sequences"]}
    const p=await project({config,run:({argv})=>argv.length===3?pass:{...pass,...invalid}})
    await p.step()
    assert.match(await p.submit([edit]),/generated verification failed/)
    const runs=p.calls.filter(c=>c.name==="run_smart")
    assert.equal(runs.length,2)
    assert.ok(runs.every(r=>r.input.require_isolation))
    assert.ok((await p.step()).tools.patch_lines)
  }
})

test("a fixed diagnostic trace never earns verification",async()=>{
  const config={traceArgv:["python","trace.py"]}
  const p=await project({config,run:()=>({...pass,stdout_preview:"size 0 -> 1"})})
  assert.ok((await p.step()).tools.trace_sequence)
  assert.match(await p.invoke("trace_sequence"),/size 0 -> 1/)
  assert.deepEqual(Object.keys((await p.step()).tools),["patch_lines"])
  assert.match(await p.submit([edit]),/No tests run/)
})

test("verification interruption can retry only on the saved version",async()=>{
  let n=0
  const p=await project({verify:async()=>{if(++n===1)throw Error("offline");return {passed:true}}})
  await p.step()
  assert.match(await p.submit([edit]),/unavailable/)
  assert.deepEqual(Object.keys((await p.step()).tools),["verify_patch"])
  assert.match(await p.invoke("verify_patch"),/checks passed/)
  assert.equal(p.writes().length,1)
})

test("keep the first assertion and omit passing output",()=>{
  const detail=failureTrace("ok\nTraceback (most recent call last):\nAssertionError: A\n=========\nAssertionError: B")
  assert.match(detail,/AssertionError: A/)
  assert.doesNotMatch(detail,/ok|AssertionError: B/)
})

test("reported line numbers in a larger checkout are not edit anchors",async()=>{
  const trace='Traceback (most recent call last):\n  File "pkg/code.py", line 189, in take\n    x = 0\nValueError: bad input'
  const p=await project({config:{trace}})
  assert.match((await p.step()).system[0].text,/Trace statement matches C.take line 4/)
})

test("suggestions abstain on ambiguous, sparse or unsupported inputs",()=>{
  const pick=(body,cases)=>suggest(["def pick(a, b):","    "+body],{symbol:"pick",line:2,end:2},
    cases.map(x=>"self.assertEqual(pick("+x[0]+"), "+x[1]+")").join("\n"))
  assert.equal(pick("return a + b",[["4, 2","8"]]),undefined)
  assert.equal(pick("return a + b",[["4, 2","8"],["4, 2","8"]]),undefined)
  assert.equal(pick("return a + b",[["4, 2","8"],["4, 2","7"]]),undefined)
  assert.equal(pick("return a + b",[["4, 2","8"],["5, 2","10"],["3, 7","14"]]),undefined)
  assert.equal(pick("return a + b",[["4, 2","8"],["boom(), 2","10"]]),undefined)
  assert.equal(pick("return a + b",[["0, 1","0"],["0, 3","0"]]),undefined)
  assert.equal(pick("return a + b",[["0, 1","1"],["0, 3","3"]]),undefined)
  assert.deepEqual(pick("return a + b",[["4, 2","8"],["5, 2","10"]]),[{line:2,body:"return a * b"}])
  assert.deepEqual(pick("return a[b:]",[["'xyz', 2","'xy'"],["'abc', 1","'a'"]]),[{line:2,body:"return a[:b]"}])
  assert.deepEqual(pick("return a >= 3 or not b",[["4, True","False"],["2, False","False"],["3, False","True"]]),[{line:2,body:"return a >= 3 and not b"}])
})

const stagedConfig={stage:true,suggestions:true,publicArgv,symbols:["cost"]}
const stagedPages={
  "src/code.py":{text:"def cost(x, active):\n    if active:\n        return x + 5\n    return x - 2",
    functions:["cost"],body_ranges:[{symbol:"cost",line:2,end:4}]},
  "tests/check.py":{text:["10, True), 5","20, True), 15","10, False), 12","20, False), 22"]
    .map(s=>"self.assertEqual(cost("+s+")").join("\n")}
}
test("batched inspection requires every pinned path and hash even with identical hashes",async()=>{
  for(const mode of ["ok","missing","duplicate","redacted","stale"]){
    const p=await project({config:{stage:true,autoRepair:true,publicArgv},pages:stagedPages,run:()=>pass,
      related:names=>{
        const rows=names.map(path=>({path,expected_hash:"fixed"}))
        if(mode==="missing")rows.pop()
        if(mode==="duplicate")rows[1]=rows[0]
        if(mode==="redacted")rows[1].redacted=true
        if(mode==="stale")rows[1].expected_hash="other"
        return rows.reverse()
      }})
    await p.step()
    const output=await p.invoke("apply_suggestion",{id:1})
    assert.match(output,mode==="ok"?/Public checks passed/:/changed outside/)
    assert.equal(p.writes().length,mode==="ok"?1:0)
    const checks=p.calls.filter(c=>c.name==="inspect"&&c.input.start===1)
    assert.equal(checks.length,mode==="ok"?3:1)
    assert.deepEqual(checks[0].input.also,["tests/check.py","API.md"])
  }
})
test("auto repair proposes verified-by-example edits but permits a direct manual alternative",async()=>{
  const p=await project({config:{stage:true,autoRepair:true,publicArgv},pages:stagedPages,run:()=>pass})
  const e=await p.step()
  assert.deepEqual(Object.keys(e.tools).sort(),["apply_suggestion","patch_lines"])
  assert.match(await p.invoke("patch_lines",{line:3,body:"return x - 5",also:[{line:4,body:"return 2 + x"}]}),/Public checks passed/)
  assert.equal(p.writes().length,1)
  assert.equal(p.writes()[0].scoped.edits[1].body,"return 2 + x")
})
test("auto repair joins independent supported functions, then falls back on rejection",async()=>{
  const pages={
    "src/code.py":{text:"def cost(a, b):\n    return a + b\ndef total(a, b):\n    return a - b",
      functions:["cost","total"],body_ranges:[{symbol:"cost",line:2,end:2},{symbol:"total",line:4,end:4}]},
    "tests/check.py":{text:["cost(8, 3), 5","cost(12, 4), 8","total(8, 3), 11","total(12, 4), 16"]
      .map(s=>"self.assertEqual("+s+")").join("\n")}
  }
  const routes=[]
  const p=await project({pages,config:{autoRepair:true,stage:true,publicArgv},
    observe:(name,value)=>{if(name==="route")routes.push(value)},
    stageResult:()=>({status:"REJECTED",evaluation:{improved:false,remaining:["test_path_001"],
      regressed:["test_path_001"],failure:"AssertionError: state after [3, 1]"}})})
  assert.ok((await p.step()).tools.apply_suggestion)
  assert.match(await p.invoke("apply_suggestion",{id:1}),/Regressed.*test_path_001/)
  assert.deepEqual(p.writes()[0].scoped.edits.map(e=>e.symbol),["cost","total"])
  assert.deepEqual(Object.keys((await p.step()).tools),["patch_lines"])
  assert.deepEqual(routes,["examples","manual"])
})
test("auto repair can submit justified linked methods once and pin an approved behavior module",async()=>{
  const config={stage:true,autoRepair:true,behaviorModule:"check_behavior",
    publicArgv:[...publicArgv,"check_api","check_behavior"]}
  const p=await project({config,native:true,run:()=>pass})
  assert.deepEqual(Object.keys((await p.step()).tools),["patch_lines"])
  const edit={line:4,end:5,body:"return 1",also:[{line:7,body:"return 2"}]}
  assert.match(await p.invoke("patch_lines",{...edit,reason:"small"}),/specific single-line reason/)
  assert.equal(p.writes().length,0)
  const reason="Both methods must follow the same public contract"
  assert.match(await p.invoke("patch_lines",{...edit,reason}),/Public checks passed/)
  const writes=p.writes()
  assert.equal(writes.length,1)
  assert.equal(writes[0].scoped.refactor_reason,reason)
  assert.deepEqual(writes[0].scoped.stage.inputs.at(-1),{path:"check_behavior.py",hash:"fixed"})
  const unapproved=await project({config:{...config,publicArgv},native:true})
  await assert.rejects(unapproved.step(),/approved python/)
  await assert.rejects(project({config:{...config,behaviorModule:"../unsafe"}}),/top-level/)
  await assert.rejects(project({config:{autoRepair:true}}),/staging/)
})
test("auto repair resolves complete named bodies against current scope before staging",async()=>{
  const config={stage:true,autoRepair:true,publicArgv}
  const p=await project({config,native:true,run:()=>pass})
  await p.step()
  const input={method:"C.take",body:"return 1",also:[{method:"C.put",body:"return 2"}]}
  assert.match(await p.invoke("patch_lines",input),/approve_large_refactor/)
  assert.equal(p.writes().length,0)
  assert.match(await p.invoke("patch_lines",{...input,reason:"Both methods must return the new identifiers"}),/Public checks passed/)
  assert.deepEqual(p.writes()[0].scoped.edits.map(e=>[e.symbol,e.line,e.end]),[["C.take",4,5],["C.put",7,7]])
  const q=await project({config:{...config,symbols:["C.take"]},native:true})
  await q.step()
  assert.match(await q.invoke("patch_lines",input),/exact method/)
  assert.match(await q.invoke("patch_lines",{method:"C.take",line:4,body:"return 0"}),/without line/)
  assert.equal(q.writes().length,0)
})
test("redundant matching method ranges are accepted, while ambiguous or mismatched ranges remain rejected",async()=>{
  const config={stage:true,autoRepair:true,publicArgv}
  for(const input of [
    {method:"C.put",line:7,body:"return 2"},
    {method:"C.take",line:4,end:5,body:"return 1",reason:"Replace the complete method body safely"}
  ]){
    const p=await project({config,native:true,run:()=>pass})
    await p.step()
    assert.match(await p.invoke("patch_lines",input),/Public checks passed/)
    assert.equal(p.writes().length,1)
  }
  for(const input of [
    {method:"C.take",line:4,body:"return 1"},
    {method:"C.take",line:4,end:4,body:"return 1"},
    {method:"C.put",line:4,body:"return 1"}
  ]){
    const p=await project({config,native:true,run:()=>pass})
    await p.step()
    assert.match(await p.invoke("patch_lines",input),/exact method/)
    assert.equal(p.writes().length,0)
  }
})

test("an explicitly delimited body embedded in a method is recovered within the same scope",async()=>{
  for(const marker of ["<body>","body>"]){
    const p=await project({config:{stage:true,autoRepair:true,publicArgv},native:true,run:()=>pass})
    const tools=(await p.step()).tools
    assert.deepEqual(tools.patch_lines.input.required,[])
    const result=await p.invoke("patch_lines",{method:"C.put\n"+marker+"\nreturn 2",
      reason:"Replace the complete body with the intended result"})
    assert.match(result,/Public checks passed/)
    assert.equal(p.writes()[0].scoped.edits[0].symbol,"C.put")
    assert.equal(p.writes()[0].scoped.edits[0].body,"return 2")
  }
  for(const input of [
    {method:"C.put"},
    {method:"C.put\nbody>\n"},
    {method:"C.put\nother>\nreturn 2"},
    {method:"C.put\nbody>\nreturn 2",body:"return 3"},
    {method:"Unknown.put\nbody>\nreturn 2"},
  ]){
    const p=await project({config:{stage:true,autoRepair:true,publicArgv},native:true,run:()=>pass})
    await p.step()
    assert.match(await p.invoke("patch_lines",{...input,reason:"Replace the complete body with the intended result"}),/Repair error/)
    assert.equal(p.writes().length,0)
  }
})
test("a reproduced gain over baseline cannot discard an earlier confirmed fix",async()=>{
  let n=0
  const p=await project({pages:stagedPages,config:{stage:true,publicArgv,autoRepair:true,suggestions:false},
    run:()=>pass,stageResult:()=>({status:"REJECTED",evaluation:{
      improved:true,reproduced:true,remaining:["test_tail"],failure:"AssertionError: tail",
      candidate_failures:3-n,fixed:++n===1?["test_first"]:["test_other","test_new"]}})})
  await p.step()
  await p.invoke("patch_lines",{line:3,body:"return x - 5"})
  assert.match(await p.invoke("patch_lines",{line:3,body:"return x - 6"}),/no longer confirmed: test_first/)
  assert.match((await p.step()).system[0].text,/Unsaved improvements.*return x - 5/)
})

test("reproduced partial progress resets the stall budget but not the absolute request cap",async()=>{
  let n=0
  const p=await project({pages:stagedPages,config:{stage:true,publicArgv,autoRepair:true,suggestions:false},
    run:()=>pass,stageResult:()=>{
      n++
      return {status:"REJECTED",evaluation:{improved:n===1||n===3,reproduced:true,
        remaining:["test_tail"],failure:"AssertionError: tail",
        candidate_failures:n===1?3:2,fixed:n<3?["test_a"]:["test_a","test_b"]}}
    }})
  await p.step()
  for(let i=1;i<=3;i++)await p.invoke("patch_lines",{line:3,body:"return x - "+i})
  assert.ok((await p.step()).tools.patch_lines,"a newly improved draft must remain editable")
  for(let i=4;i<=6;i++)await p.invoke("patch_lines",{line:3,body:"return x - "+i})
  assert.equal((await p.step()).tools.patch_lines,undefined,"the six-request cap still applies")
})

test("an unmeasured claimed improvement does not reset the stall budget",async()=>{
  const p=await project({pages:stagedPages,config:{stage:true,publicArgv,autoRepair:true,suggestions:false},
    run:()=>pass,stageResult:()=>({status:"REJECTED",evaluation:{improved:true,reproduced:true,
      remaining:["test_tail"],failure:"AssertionError: tail",fixed:[]}})})
  await p.step()
  for(let i=1;i<=3;i++)await p.invoke("patch_lines",{line:3,body:"return x - "+i})
  assert.equal((await p.step()).tools.patch_lines,undefined)
})
test("only a displayed, session-bound ID can submit both staged edits",async()=>{
  const p=await project({pages:stagedPages,config:stagedConfig,run:()=>pass})
  const a=await p.step()
  assert.ok(a.tools.apply_suggestion)
  assert.match(a.system[0].text,/3\|return x - 5\n4\|return x \+ 2/)
  await p.step("build","other")
  assert.match(await p.invoke("apply_suggestion",{id:1},"other"),/current suggestion/)
  assert.match(await p.invoke("apply_suggestion",{id:1,body:"return 0"}),/current suggestion/)
  assert.match(await p.invoke("apply_suggestion",{id:2}),/Retry apply_suggestion with \{"id":1\}/)
  assert.equal(p.writes().length,0)
  assert.match(await p.invoke("apply_suggestion",{id:1}),/Public checks passed/)
  assert.equal(p.writes().length,1)
  const {edits,stage}=p.writes()[0].scoped
  assert.deepEqual(edits.map(e=>e.line),[3,4])
  assert.deepEqual(stage.argv,publicArgv)
  assert.equal(stage.inputs.length,2)
  await assert.rejects(p.invoke("apply_suggestion",{id:1}),/No active edit/)
})
test("a reproduced partial draft stays off disk and merges by original ranges",async()=>{
  let tries=0
  const p=await project({pages:stagedPages,config:{...stagedConfig,suggestions:false},run:()=>pass,
    stageResult:()=>++tries===1?{status:"REJECTED",evaluation:{improved:true,reproduced:true,remaining:["test_tail"],failure:"AssertionError: tail"}}:null})
  await p.step()
  assert.match(await p.invoke("patch_lines",{line:3,body:"return x - 5"}),/No write.*test_tail/)
  assert.match((await p.step()).system[0].text,/Unsaved improvements/)
  assert.match(await p.invoke("patch_lines",{line:4,body:"return x + 2"}),/checks passed/)
  assert.equal(p.writes()[1].expected_hash,"1")
  assert.equal(p.writes()[1].scoped.edits.length,2)
})
test("stage support is negotiated before any write and arbitrary trace output cannot authorize suggestions",async()=>{
  const old=await project({config:stagedConfig})
  await assert.rejects(old.step(),/matching SlopGate/)
  const p=await project({pages:stagedPages,config:{stage:true,publicArgv}})
  assert.equal((await p.step()).tools.apply_suggestion,undefined)
  await p.submit([{line:3,body:"return x + 5"},{line:4,body:"return x + 2"}])
  assert.deepEqual(p.writes()[0].scoped.edits.map(e=>e.line),[4])
})
test("boundary changes retain the branch and use inclusive tests",()=>{
  const rows=["def free(n):","    if n > 5:","        return True","    return False"]
  const cases=[4,5,6,7].map(x=>"self.assertEqual(free("+x+"), "+(x>=5?"True":"False")+")")
  assert.deepEqual(suggest(rows,{symbol:"free",line:2,end:4},cases.join("\n")),[{line:2,body:"if n >= 5:"}])
})


test("stepwise offers a choice, suppresses hidden manual calls and can recover without writing",async()=>{
  const p=await project({pages:stagedPages,config:{...stagedConfig,stepwise:true},run:()=>pass})
  const first=await p.step()
  assert.deepEqual(Object.keys(first.tools).sort(),["apply_suggestion","skip_suggestion"])
  assert.match(await p.invoke("patch_lines",{line:3,body:"return x - 5"}),/skip the current proposal/)
  assert.match(await p.invoke("skip_suggestion"),/No write/)
  assert.equal(p.writes().length,0)
  assert.deepEqual(Object.keys((await p.step()).tools),["patch_lines"])
  assert.match(await p.invoke("apply_suggestion",{id:1}),/current suggestion/)
  assert.equal(p.writes().length,0)
})
test("stepwise focuses one test and advances to the next failing method on a partial pass",async()=>{
  const p=await project({config:{stage:true,stepwise:true,publicArgv,symbols:["C.take","C.put"]},
    pages:{"tests/check.py":{text:"def test_first():\n    c.take()\ndef test_second():\n    c.put()",
      body_ranges:[{symbol:"test_first",line:2,end:2},{symbol:"test_second",line:4,end:4}]}},
    run:()=>({status:"FAIL",outcome:"assertion_failure",stderr_preview:"AssertionError: test_first"}),
    stageResult:()=>({status:"REJECTED",evaluation:{improved:true,reproduced:true,remaining:["check.test_second"],failure:"AssertionError: count"}})})
  const first=await p.step()
  assert.match(first.system[0].text,/Start with C.take lines 4\.\.5/)
  assert.deepEqual(first.tools.patch_lines.input.required,["line","body"])
  await p.invoke("patch_lines",{line:4,body:"x = 1"})
  const next=await p.step()
  assert.match(next.system[0].text,/Start with C.put lines 7\.\.7/)
  assert.match(next.system[0].text,/Unsaved improvements/)
})

test("a partial range cannot leave an unreachable duplicate after multiple changes",async()=>{
  const p=await project({config:{symbols:["f"]},pages:{"src/code.py":{
    functions:["f"],body_ranges:[{symbol:"f",line:2,end:6}],
    text:"def f(x):\n    if x <= 0:\n        return -1\n    if x >= 9:\n        return 1\n    return 0"}}})
  await p.step()
  assert.match(await p.invoke("patch_lines",{line:2,end:3,body:"if x < 0:\n    return -1\nif x > 9:\n    return 1\nreturn 0"}),/unreachable.*2, 4/)
  assert.equal(p.writes().length,0)
})

test("simultaneous contexts share one version and duplicate approvals coalesce",async()=>{
  const statuses=[]
  const p=await project({config:stagedConfig,pages:stagedPages,run:()=>pass,
    observe:(name,data)=>{if(name==="status")statuses.push(data)}})
  await Promise.all([p.step(),p.step()])
  assert.equal(p.calls.filter(c=>c.name==="probe").length,1)
  const [first,second,conflict]=await Promise.all([
    p.invoke("apply_suggestion",{id:1}),p.invoke("apply_suggestion",{id:1}),
    p.invoke("patch_lines",{line:3,body:"return 9"})])
  assert.equal(first,second)
  assert.match(first,/Public checks passed/)
  assert.match(conflict,/Another edit was in progress/)
  assert.equal(p.writes().length,1)
  assert.equal(statuses.at(-1).status,"verified")
  assert.equal(statuses.at(-1).attempts,1)
  assert.equal(statuses.at(-1).version,"2")
})

test("a conflicting concurrent edit reports the completed edit outcome without applying stale arguments",async()=>{
  const p=await project({config:stagedConfig,pages:stagedPages,run:()=>pass})
  await p.step()
  const [first,conflict]=await Promise.all([
    p.invoke("apply_suggestion",{id:1}),
    p.invoke("patch_lines",{line:4,body:"x = 9"})
  ])
  assert.match(first,/Public checks passed/)
  assert.match(conflict,/Another edit was in progress/)
  assert.match(conflict,/Previous edit result:.*Public checks passed/s)
  assert.match(conflict,/Inspect the current version/)
  assert.equal(p.writes().length,1)
})
test("status distinguishes an invalid edit from a staged regression",async()=>{
  const reports=[]
  const p=await project({config:stagedConfig,pages:structuredClone(stagedPages),run:()=>pass,
    observe:(key,value)=>{if(key==="status")reports.push(value)},
    stageResult:()=>({status:"REJECTED",evaluation:{improved:false,reproduced:true,
      remaining:["test_total"],failure:"AssertionError: wrong total"}})})
  await p.step()
  await p.invoke("apply_suggestion",{id:22})
  assert.equal(reports.at(-1).status,"invalid_edit")
  await p.invoke("apply_suggestion",{id:1})
  assert.equal(reports.at(-1).status,"verification_failed")
})
test("a changed caller invalidates a previous success and the final status",async()=>{
  const statuses=[]
  const p=await project({config:stagedConfig,pages:structuredClone(stagedPages),run:()=>pass,
    observe:(key,value)=>{if(key==="status")statuses.push(value)}})
  await p.step()
  await p.invoke("apply_suggestion",{id:1})
  assert.equal(statuses.at(-1).status,"verified")
  const saved=await p.step()
  assert.match(saved.system[0].text,/configured checks passed/)
  const other=structuredClone(stagedPages)
  const q=await project({config:stagedConfig,pages:other,run:()=>pass,
    observe:(key,value)=>{if(key==="status")statuses.push(value)}})
  await q.step()
  await q.invoke("apply_suggestion",{id:1})
  other["tests/check.py"].expected_hash="new"
  assert.match((await q.step()).system[0].text,/stale/)
  assert.equal(statuses.at(-1).status,"saved_unverified")
})
test("small context offers a single decision, and an unused proposal stays unsaved",async()=>{
  const p=await project({config:{...stagedConfig,autoRepair:true,contextTokens:6144},pages:stagedPages})
  assert.deepEqual(Object.keys((await p.step()).tools).sort(),["apply_suggestion","skip_suggestion"])
  const again=await p.step()
  assert.match(again.system[0].text,/Proposal still pending/)
  assert.equal(p.writes().length,0)
  await p.invoke("skip_suggestion")
  assert.deepEqual(Object.keys((await p.step()).tools),["patch_lines"])
})
test("a witnessed precedence conflict proposes only the original adjacent guards",async()=>{
  const pages={"src/code.py":{functions:["Store.put"],body_ranges:[{symbol:"Store.put",line:3,end:5}],
    text:"class Store:\n    def put(self,n):\n        if self.full: raise OverflowError(n)\n        if self.closed: raise RuntimeError('closed')\n        self.value = n"}}
  const trace="AssertionError: result after [1, 2] expected ('raise', <class 'RuntimeError'>, ('closed',)), observed ('raise', <class 'OverflowError'>, (2,)) | Step 2 | Operation Store.put"
  const config={stage:true,autoRepair:true,behaviorModule:"check_ops",publicArgv:[...publicArgv,"check_ops"]}
  let n=0
  const p=await project({config,pages,run:()=>++n===1?{outcome:"assertion_failure",stderr_preview:trace}:pass})
  const first=await p.step()
  assert.match(first.system[0].text,/swaps two validation guards/)
  assert.equal(p.writes().length,0)
  assert.match(await p.invoke("apply_suggestion",{id:1}),/Public checks passed/)
  const [swap]=p.writes()[0].scoped.edits
  assert.equal(swap.body,"if self.closed: raise RuntimeError('closed')\nif self.full: raise OverflowError(n)")
  for(const bad of [trace.replace("Store.put","Other.put"),trace.replace("RuntimeError","KeyError")]){
    const q=await project({config,pages,run:()=>({outcome:"assertion_failure",stderr_preview:bad})})
    assert.equal((await q.step()).tools.apply_suggestion,undefined)
  }
})
test("state feedback prioritizes the first divergent operation and its writer",async()=>{
  const trace="state after [1, 2, 3] expected 3, observed 0 | Step 3 | Operation Counter.total\n"+
    "state after [1, 2] expected 2, observed 1 | Step 2 | Operation Counter.total | Last state change Counter.add at step 1"
  assert.match(failureTrace(trace),/Step 2/)
  const p=await project({pages:{"src/code.py":{text:"class Counter:\n    def add(self,n):\n        self.value += 1\n    def total(self):\n        return self.value",
      functions:["Counter.add","Counter.total"],body_ranges:[{symbol:"Counter.add",line:3,end:3},{symbol:"Counter.total",line:5,end:5}]}},
    config:{stage:true,autoRepair:true,publicArgv,trace}})
  assert.match((await p.step()).system[0].text,/self.value before Counter.total in Counter.add line 3/)
})

test("a retained draft can be revised when the trace identifies its state-changing method",async()=>{
  const source="class Counter:\n    def add(self,n):\n        self.value += n\n    def total(self):\n        return self.value"
  const caller="class Public:\n    def test_total(self):\n        c = Counter()\n        c.add(1)\n        self.assertEqual(c.total(), 0)"
  const failure="test_total | expected 0, actual 1 | Call Counter.total at test line 5 | Observed Counter.add line 3 self {'value': 0} -> {'value': 1}"
  const p=await project({pages:{"src/code.py":{text:source,functions:["Counter.add","Counter.total"],
      body_ranges:[{symbol:"Counter.add",line:3,end:3},{symbol:"Counter.total",line:5,end:5}]},
      "tests/check.py":{text:caller,body_ranges:[{symbol:"Public.test_total",line:3,end:5}]}},
    config:{stage:true,autoRepair:true,publicArgv,suggestions:false},run:()=>pass,
    stageResult:()=>({status:"REJECTED",evaluation:{improved:true,reproduced:true,
      remaining:["test_total"],failure,candidate_failures:1,fixed:["test_other"]}})})
  await p.step()
  const response=await p.invoke("patch_lines",{method:"Counter.add",body:"self.value += n + 1",reason:"Preserve valid counter state transitions"})
  assert.match(response,/Next check Counter\.total/)
  assert.match(response,/Counter\.add.*state change/i)
  assert.doesNotMatch(response,/Do not resubmit those edits/)
  assert.match(response,/revise/i)
  await p.invoke("patch_lines",{method:"Counter.add",body:"self.value += n - 1",reason:"Correct the observed state change"})
  const edits=p.writes()[1].scoped.edits
  assert.equal(edits.length,1)
  assert.equal(edits[0].body,"self.value += n - 1")
})

test("a trace cannot add a drafted writer that the failing caller does not reference",async()=>{
  const source="class Counter:\n    def add(self,n):\n        self.value += n\n    def total(self):\n        return self.value"
  const caller="class Public:\n    def test_total(self):\n        c = Counter()\n        self.assertEqual(c.total(), 0)"
  const failure="test_total | expected 0, actual 1 | Call Counter.total at test line 4 | Observed Counter.add line 3 self {'value': 0} -> {'value': 1}"
  const p=await project({pages:{"src/code.py":{text:source,functions:["Counter.add","Counter.total"],
      body_ranges:[{symbol:"Counter.add",line:3,end:3},{symbol:"Counter.total",line:5,end:5}]},
      "tests/check.py":{text:caller,body_ranges:[{symbol:"Public.test_total",line:3,end:4}]}},
    config:{stage:true,autoRepair:true,publicArgv,suggestions:false},run:()=>pass,
    stageResult:()=>({status:"REJECTED",evaluation:{improved:true,reproduced:true,
      remaining:["test_total"],failure,candidate_failures:1,fixed:["test_other"]}})})
  await p.step()
  const response=await p.invoke("patch_lines",{method:"Counter.add",body:"self.value += n + 1",reason:"Preserve valid counter state transitions"})
  assert.match(response,/Next check Counter\.total/)
  assert.doesNotMatch(response,/Counter\.add has a reported state change/)
})

test("a stalled caller points to an in-scope local helper from the current call graph",async()=>{
  const source="def choose(jobs, cap):\n    return 0\ndef take(jobs, cap):\n    i = choose(jobs, cap)\n    return jobs.pop(i)"
  const caller="class Public:\n    def test_choice(self):\n        self.assertEqual(take([], 5), None)"
  const pages={"src/code.py":{text:source,functions:["choose","take"],
      body_ranges:[{symbol:"choose",line:2,end:2},{symbol:"take",line:4,end:5}],
      call_graph:{edges:[{from:"take",to:"src.code.choose",line:4}],partial:false}},
    "tests/check.py":{text:caller,body_ranges:[{symbol:"Public.test_choice",line:3,end:3}]}}
  const p=await project({pages,config:{stage:true,autoRepair:true,publicArgv,suggestions:false},run:()=>pass,
    stageResult:()=>({status:"REJECTED",evaluation:{improved:true,reproduced:true,
      remaining:["test_choice"],failure:"test_choice | expected None, actual 0 | Call take at test line 3",
      candidate_failures:1,fixed:["test_other"]}})})
  await p.step()
  const response=await p.invoke("patch_lines",{method:"take",body:"i = choose(jobs, cap)\nreturn jobs.pop(i)",
    reason:"Preserve the caller contract while selecting a job"})
  assert.match(response,/Possible local helper.*choose/)
  for(const edge of [{from:"take",to:"other.choose",line:4},
                     {from:"take",to:"src.code.choose",line:2},
                     {from:"choose",to:"src.code.take",line:4}]){
    const unrelated=structuredClone(pages)
    unrelated["src/code.py"].call_graph.edges=[edge]
    const q=await project({pages:unrelated,config:{stage:true,autoRepair:true,publicArgv,suggestions:false},run:()=>pass,
      stageResult:()=>({status:"REJECTED",evaluation:{improved:true,reproduced:true,
        remaining:["test_choice"],failure:"test_choice | expected None, actual 0 | Call take at test line 3",
        candidate_failures:1,fixed:["test_other"]}})})
    await q.step()
    const result=await q.invoke("patch_lines",{method:"take",body:"i = choose(jobs, cap)\nreturn jobs.pop(i)",
      reason:"Preserve the caller contract while selecting a job"})
    assert.doesNotMatch(result,/Possible local helper/)
  }
})
