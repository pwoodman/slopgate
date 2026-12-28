import assert from "node:assert/strict"
import {test} from "node:test"
import {Repair} from "../install/repair.mjs"
import {warnOnRepeat} from "../install/loop.mjs"

const failure = (id, test="test_x")=>({type:"tool",tool:"slopgate_run_smart",
  state:{status:"completed",input:{argv:["python","-m","unittest"]},
  output:"FAIL exit=1 log_id=run-"+id+" "+test+"\nAssertionError"}})
const reader = tool=>({type:"tool",tool,state:{status:"completed"}})
const cycle = id=>[reader("slopgate_read_log"),reader("slopgate_inspect"),failure(id)]
const wrap=parts=>({info:{role:"assistant"},parts})
test("a repeated suite gets one warning and retains the failure",()=>{
  const parts=[...cycle("aa"),...cycle("bb"),...cycle("cc")]
  const last=parts.at(-1)
  const before=last.state.output
  warnOnRepeat([wrap(parts)])
  warnOnRepeat([wrap(parts)])
  assert.ok(last.state.output.startsWith(before))
  assert.equal(last.state.output.split("Stop rerunning").length,2)
})
test("edits, successful runs, changed failures and different commands reset the warning",()=>{
  const green=failure("a")
  green.state.output="PASS"
  const other=failure("b")
  other.state.input.argv.push("other")
  for (const change of [reader("slopgate_patch_exact"),reader("bash"),green,other,failure("a","test_y")]){
    const last=failure("dd")
    warnOnRepeat([wrap([...cycle("a"),...cycle("b"),change,last])])
    assert.equal(last.state.output,failure("dd").state.output)
  }
})
test("a second identical failure after diagnosis gets actionable guidance",()=>{
  const last=failure("bb")
  warnOnRepeat([wrap([failure("aa"),reader("slopgate_diagnose"),last])])
  assert.match(last.state.output,/Stop rerunning/)
})
test("a new cause in the same case does not inherit the retry warning",()=>{
  const last=failure("bb")
  last.state.output=last.state.output.replace("AssertionError","ModuleNotFoundError: missing")
  warnOnRepeat([wrap([failure("aa"),last])])
  assert.doesNotMatch(last.state.output,/Stop rerunning/)
})
test("a new user turn ends the sequence",()=>{
  const last=failure("a")
  warnOnRepeat([wrap([...cycle("a"),...cycle("a")]),{info:{role:"user"},parts:[]},wrap([last])])
  assert.equal(last.state.output,failure("a").state.output)
})

test("the installed repair plugin includes fixture and boundary guidance and preserves the existing system text",async()=>{
  const hooks=await Repair({directory:process.cwd()})
  const session={system:["existing settings"]}
  await hooks["experimental.chat.system.transform"]({},session)
  assert.equal(session.system[0],"existing settings")
  for(const text of ["slopgate_begin_task","valid zero","imported project helpers"]){
    assert.ok(session.system.some(message=>message.includes(text)))
  }
  const messages=[wrap([...cycle("aa"),...cycle("bb"),...cycle("cc")])]
  await hooks["experimental.chat.messages.transform"]({},{messages})
  assert.match(messages[0].parts.at(-1).state.output,/Stop rerunning/)
})
