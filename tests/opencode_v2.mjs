import assert from "node:assert/strict"
import {test} from "node:test"
import plugin from "../install/opencode-v2/index.js"

const context = async (agent, tools, messages = []) => {
  const system = [{type:"text", text:"existing"}]
  let callback
  await plugin.setup({
    location:{directory:process.cwd()},
    session:{hook:async (name, fn) => {
      assert.equal(name, "context")
      callback = fn
    }},
  })
  await callback({agent, tools, messages, system})
  assert.equal(system[0].text, "existing")
  return system.slice(1).map(part => part.text).join(" ")
}

const general = {slopgate_inspect:{}, slopgate_repo_map:{}, slopgate_impact:{},
  slopgate_begin_task:{}, slopgate_patch_exact:{}}
const repair = {slopgate_inspect:{}, slopgate_begin_task:{input:{required:["argv"]}},
  slopgate_patch_exact:{}}

test("v2 prompts follow available tools, agent and repair schema", async () => {
  assert.equal(await context("plan", {execute:{}}), "")
  const plan = await context("plan", general)
  assert.match(plan, /slopgate_repo_map/)
  assert.match(plan, /slopgate_inspect/)
  assert.doesNotMatch(plan, /patch_exact|begin_task/)
  assert.doesNotMatch(await context("plan", repair), /patch_exact|begin_task/)
  assert.match(await context("build", general), /slopgate_patch_exact.*expected_hash, search and replace/)
  assert.match(await context("build", repair), /valid zero/)
})

const result = (name, value) => ({role:"tool", content:[
  {type:"tool-result", id:name, name, result:{type:"text", value}},
]})
const read = () => result("read", "Read file a.py, lines 1-2\n1: first\r\n2: last\r")
const inspect = () => result("slopgate_inspect", "a.py:1-2 expected_hash=v1234567890abcdef\nfirst\nlast")

test("v2 keeps one copy and the version in either order", async () => {
  for (const messages of [[read(),inspect()], [inspect(),read()]]) {
    await context("plan", general, messages)
    const texts = messages.map(m => m.content[0].result.value)
    assert.equal(texts.filter(s => s.includes("first")).length, 1)
    assert.match(texts.join(""), /expected_hash=v1234567890abcdef/)
  }
})

test("v2 compacts repeated native reads within a user turn", async () => {
  const messages = [read(), read(), inspect()]
  await context("plan", general, messages)
  const texts = messages.map(m => m.content[0].result.value)
  assert.equal(texts.filter(s => s.includes("first")).length, 1)
  assert.match(texts[1], /Identical source already shown by read/)
  assert.match(texts[2], /expected_hash=v1234567890abcdef/)
})

test("v2 preserves changed reads, partial reads, extra instructions and edits", async () => {
  for (const messages of [
    [read(), result("edit","changed"), inspect()],
    [result("read", "Read file a.py, lines 1-2\n1: first\n2: changed"), inspect()],
    [result("read", "Read file a.py, lines 2-3\n2: first\n3: last"), inspect()],
    [result("read", read().content[0].result.value + "\nKeep this."), inspect()],
  ]) {
    const original = structuredClone(messages)
    await context("build", general, messages)
    assert.deepEqual(messages, original)
  }
})

const page = (start, hash = "a".repeat(64), input = {}) => {
  const name = "slopgate_inspect"
  const id = "call-" + start
  const args = {path:"src/mcp.rs", start, end:start + 1, ...input}
  const reply = result(name, `${args.path}:${start}-${start + 1} expected_hash=${hash}\nfirst\nlast`)
  reply.content[0].id = id
  return [{role:"assistant", content:[{type:"tool-call", id, name, input:args}]}, reply]
}

test("v2 pauses an uninterrupted range scan and restores inspect after progress", async () => {
  const scan = [238,298,368,425,484,519,527,533].flatMap(n => page(n))
  const tools = {...general, read:{}, grep:{}}
  assert.match(await context("build", tools, scan), /paused/)
  assert.equal(tools.slopgate_inspect, undefined)
  assert.ok(tools.read && tools.grep && tools.slopgate_patch_exact)
  for (const change of [
    [result("slopgate_patch_exact", "Patched")], [result("grep", "match")],
    [{role:"user",content:[]}], page(539, "b".repeat(64)),
    page(539, undefined, {path:"src/other.rs"}), page(539, undefined, {cursor:"next"}),
    page(539, undefined, {full:true}), page(539, undefined, {also:["test.rs"]}),
  ]) {
    const fresh = {...general}
    await context("plan", fresh, [...scan,...change])
    assert.ok(fresh.slopgate_inspect)
  }
})

test("v2 recognizes a repeated sweep even when ranges alternate", async () => {
  const scan = [238,298,238,298].flatMap(n => page(n))
  const tools = {...general}
  const hint = await context("plan", tools, scan)
  assert.match(hint, /Summarize/)
  assert.doesNotMatch(hint, /patch_exact/)
  assert.equal(tools.slopgate_inspect, undefined)
  assert.match(scan[1].content[0].result.value, /first\nlast/)
  assert.match(scan[5].content[0].result.value, /expected_hash=a{64}\nIdentical range/)
})

test("v2 catches unchanged replies retained after compaction without losing the guard", async () => {
  const scan = [238,298].flatMap(n => {
    const [call, reply] = page(n)
    reply.content[0].result.value = JSON.stringify({
      expected_hash:"b".repeat(64), path:"src/mcp.rs", status:"UNVERIFIED",
      next:"Unchanged. Reuse prior content, request another range or set full=true to refresh.",
    })
    return [call,reply]
  })
  const tools = {...general}
  await context("build", tools, scan)
  assert.equal(tools.slopgate_inspect, undefined)
  const updated = JSON.parse(scan.at(-1).content[0].result.value)
  assert.equal(updated.expected_hash, "b".repeat(64))
  assert.equal(updated.status, "UNVERIFIED")
  assert.doesNotMatch(updated.next, /request another range/)
})

test("v2 pauses only the map during a map sweep", async () => {
  const tools = {...general}
  await context("plan", tools, Array.from({length:4}, () => result("slopgate_repo_map", "files")))
  assert.ok(tools.slopgate_inspect)
  assert.equal(tools.slopgate_repo_map, undefined)
})
