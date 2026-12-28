// Drive the OpenCode plugin through a real stdio MCP server. No model or network.
import assert from "node:assert/strict"
import {execFileSync, spawn} from "node:child_process"
import {mkdtemp, readFile, writeFile, mkdir, rm} from "node:fs/promises"
import {tmpdir} from "node:os"
import {join, resolve} from "node:path"
import {createInterface} from "node:readline"
import {once} from "node:events"
import {setupScoped} from "../install/opencode-v2/scoped.js"

const binary=resolve(process.argv[2])
const dir=await mkdtemp(join(tmpdir(),"sg-roundtrip-"))
const root=join(dir,"project")
const argv=["python","-m","unittest","check_api"]
const source="class Box:\n    def put(self, n):\n        self.n = 0\n    def take(self):\n        return 0\n"
const file=join(root,"box.py")
const deadline=setTimeout(()=>{throw Error("Timed out waiting for SlopGate")},90000)
let server
try{
  await mkdir(root)
  execFileSync(binary,["--root",root,"init"])
  const policy=JSON.parse(await readFile(join(root,".slopgate/policy.json"),"utf8"))
  const policyFile=join(dir,"outside.json")
  await writeFile(policyFile,JSON.stringify({...policy,allowed_commands:[argv]}))
  await writeFile(file,source)
  await writeFile(join(root,"API.md"),"take returns the last value stored by put.")
  await writeFile(join(root,"check_api.py"),`import unittest
from box import Box
class Public(unittest.TestCase):
    def test_roundtrip(self):
        b = Box()
        b.put(42)
        self.assertEqual(b.take(), 42)
`)
  server=spawn(binary,["--root",root,"serve"],{stdio:["pipe","pipe","inherit"],
    env:{...process.env,SLOPGATE_POLICY:policyFile,SLOPGATE_PROFILE:"general"}})
  const lines=createInterface({input:server.stdout})[Symbol.asyncIterator]()
  let seq=0
  async function rpc(method,params){
    const id=++seq
    server.stdin.write(JSON.stringify({jsonrpc:"2.0",id,method,params})+"\n")
    for(;;){
      const {value,done}=await lines.next()
      assert.ok(!done,"server exited")
      const row=JSON.parse(value)
      if(row.method)continue
      assert.equal(row.id,id)
      assert.ok(!row.error,JSON.stringify(row.error))
      return row.result
    }
  }
  await rpc("initialize",{clientInfo:{name:"opencode",version:"2"},protocolVersion:"2025-11-25",capabilities:{}})
  server.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
  const tools={}, calls=[], hooks={}
  let cursor
  do {
    const page=await rpc("tools/list",{cursor})
    for(const {name,inputSchema} of page.tools){
      const id="slopgate_"+name
      tools[id]={id,input:inputSchema,async execute(input){
        calls.push({name,input})
        const reply=await rpc("tools/call",{name,arguments:input})
        return {output:reply.content[0].text}
      }}
    }
    cursor=page.nextCursor
  }while(cursor)
  const ctx={tool:{list:()=>Object.values(tools),transform:f=>f({get:id=>tools[id],add:t=>tools[t.id]=t})},
    session:{hook:(name,fn)=>hooks[name]=fn}}
  await setupScoped(ctx,{target:"box.py",contract:"API.md",caller:"check_api.py",stage:true,autoRepair:true,publicArgv:argv})
  const call={agent:"build",sessionID:"local"}
  async function step(){
    const e={...call,tools:{...tools,read:{}},system:[]}
    await hooks.context(e)
    return e
  }
  const start=await step()
  assert.deepEqual(Object.keys(start.tools),["patch_lines"])
  assert.deepEqual(calls.map(c=>c.name),["inspect","inspect","inspect"])
  const edit=async args=>(await tools.patch_lines.execute(args,call)).content[0].text
  const rejected=await edit({method:"Box.put",body:"self.n = n"})
  assert.match(rejected,/retryFrom: 1/)
  assert.equal(await readFile(file,"utf8"),source)
  await step()
  assert.match(await edit({method:"Box.take",body:"return self.n",retryFrom:1}),/Public checks passed/)
  assert.match((await step()).system[0].text,/saved and the configured checks passed/)
  assert.equal(await readFile(file,"utf8"),source.replace("self.n = 0","self.n = n").replace("return 0","return self.n"))
  assert.equal(calls.filter(c=>c.name==="run_smart").length,1)
  assert.ok(calls.some(c=>c.input.versions_only))
  await writeFile(join(root,"API.md"),"New contract")
  assert.doesNotMatch((await step()).system[0].text,/saved and the configured checks passed/)
  console.log("PASS real linked retry, verified save and stale receipt invalidation")
}finally{
  if(server&&server.exitCode===null){
    const exit=once(server,"exit")
    server.stdin.end()
    await exit
  }
  clearTimeout(deadline)
  await rm(dir,{recursive:true,force:true})
}
