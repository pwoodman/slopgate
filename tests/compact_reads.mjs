import assert from "node:assert/strict"
import {test} from "node:test"
import {SlopGate} from "../install/slopgate.mjs"
import path from "node:path"

const directory = process.cwd()
const key = "v1234567890abcdef"
const read = (name="a.py", body="same") => ({
  type:"tool", tool:"read",state:{status:"completed",output:
    "<path>"+path.join(directory,name)+"</path>\n<type>file</type>\n<content>\n1: "+body+"\n\n(End of file - total 1 lines)\n</content>"}})
const inspect = () => ({type:"tool",tool:"slopgate_inspect",state:{status:"completed",output:"a.py:1-1 expected_hash="+key+"\nsame"}})
const run = async (...parts) => {
  const hooks = await SlopGate({directory})
  await hooks["experimental.chat.messages.transform"]({},{messages:parts.map(part=>({parts:[part]}))})
  return parts.map(p=>p.state.output)
}
test("both orders preserve the guarded read and one source copy",async()=>{
  for (const outputs of [await run(read(),inspect()),await run(inspect(),read())]){
    assert.equal(outputs.filter(x=>x.includes("same")).length,1)
    assert.ok(outputs.join("").includes(key))
  }
})
test("repeated complete native reads retain one copy",async()=>{
  const outputs = await run(read(),read(),inspect())
  assert.equal(outputs.filter(x=>x.includes("same")).length,1)
  assert.match(outputs[1],/Identical source already shown by read/)
  assert.ok(outputs.join("").includes(key))
})
test("real inspect probe metadata survives native read reuse in either order",async()=>{
  for(const reversed of [false,true]){
    const mcp=inspect()
    mcp.state.output+="\nsupported_probes=syntax,health,auto"
    const output=await run(...(reversed?[mcp,read()]:[read(),mcp]))
    assert.equal(output.filter(s=>s.includes("same")).length,1)
    assert.match(output.join(""),/supported_probes=syntax,health,auto/)
    assert.ok(output.join("").includes(key))
  }
})
test("user turns and unrecognized reads clear history",async()=>{
  const hooks = await SlopGate({directory})
  const first = read(), second = read()
  await hooks["experimental.chat.messages.transform"]({}, {messages:[
    {parts:[first]}, {info:{role:"user"},parts:[]}, {parts:[second]},
  ]})
  assert.match(second.state.output,/same/)
  const malformed = read()
  malformed.state.output += "\nextra"
  assert.match((await run(read(),malformed,read()))[2],/same/)
  const failed = read()
  failed.state.status = "error"
  assert.match((await run(read(),failed,read()))[2],/same/)
})
test("changed source, different paths and intervening edits are retained",async()=>{
  for (const part of [read("a.py","other"),read("b.py")]) assert.match((await run(part,inspect()))[1],/same/)
  assert.match((await run(read(),{tool:"edit",type:"tool",state:{output:"saved"}},inspect()))[2],/same/)
})
test("partial reads and instructions are never dropped",async()=>{
  for(const suffix of ["\n<system-reminder>rules</system-reminder>", "\nmore"]) {
    const r=read()
    r.state.output+=suffix
    assert.match((await run(r,inspect()))[1],/same/)
  }
})
