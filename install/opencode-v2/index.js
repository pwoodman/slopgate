// OpenCode 2 supplies model messages, not the stored session parts used by v1.
import {SlopGate} from "../slopgate.mjs"
import {Repair} from "../repair.mjs"

const messagesHook = "experimental.chat.messages.transform"
const systemHook = "experimental.chat.system.transform"

function unchangedPage(output, path) {
  if (!output.startsWith("{") || output.length > 2048) return
  try {
    const page = JSON.parse(output)
    if (page.path === path && page.status === "UNVERIFIED" &&
        typeof page.next === "string" && page.next.startsWith("Unchanged. Reuse prior content") &&
        typeof page.expected_hash === "string") return page
  } catch {
    // Only a recognized server response counts as an unchanged page.
  }
}

// Count results in the current request, not hook invocations. Retries and
// concurrent sessions must not borrow each other's read history.
function readRun() {
  let path, hash, inspections = 0, repeats = 0, maps = 0
  const seen = new Set()
  function reset() {
    path = hash = undefined
    inspections = repeats = maps = 0
    seen.clear()
  }
  function observe(tool, state) {
    const {input, output} = state
    if (tool === "slopgate_repo_map") {
      if (!maps) reset()
      maps++
      return
    }
    if (tool !== "slopgate_inspect" || !input?.path || typeof output !== "string" ||
        input.full || input.also?.length || input.cursor) {
      reset()
      return
    }
    const unchanged = unchangedPage(output, input.path)
    const header = /^(?:EOF [^\n]*\n)?[^\n]+:\d+-\d+ expected_hash=([a-f0-9]{64}|v[a-f0-9]{16})\n/.exec(output)
    const version = unchanged?.expected_hash ?? header?.[1]
    if (path !== input.path || (hash && version && version !== hash)) reset()
    path = input.path
    hash = version ?? hash
    inspections++
    if (unchanged) {
      repeats++
      // The generic server hint suggests requesting another range. That can
      // restart the same sweep. Preserve the status, path and version.
      unchanged.next = "Unchanged. Reuse the earlier source. Stop scanning this file."
      state.output = JSON.stringify(unchanged)
    } else if (header && output.length <= 100000) {
      if (seen.has(output)) {
        repeats++
        state.output = header[0] + "Identical range already shown."
      } else {
        seen.add(output)
      }
    }
  }
  function pause() {
    if (maps >= 4) return "slopgate_repo_map"
    if (inspections >= 8 || repeats >= 2) return "slopgate_inspect"
  }
  return {observe, pause}
}

// Adapt only complete numbered spans starting at line one. The shared filter
// also checks line counts, paths and source equality against the MCP result.
function numberedRead(text) {
  const match = /^Read file ([^\r\n]+), lines 1-(\d+)\n([\s\S]+)$/.exec(text)
  if (!match) return text
  return `<path>${match[1]}</path>\n<type>file</type>\n<content>\n${match[3].replace(/\r$/gm, "")}\n\n(End of file - total ${match[2]} lines)\n</content>`
}

async function transform(messages, hooks) {
  const calls = new Map()
  const results = []
  const run = readRun()
  const start = messages.findLastIndex(message => message.role === "user")
  const adapted = messages.slice(Math.max(0, start)).map(({role, content}) => {
    const parts = []
    for (const part of content) {
      if (part.type === "tool-call") calls.set(part.id, part.input)
      if (part.type !== "tool-result") continue
      const text = part.result.type === "text" ? part.result.value : undefined
      const output = part.name === "read" && text && text.length <= 100000
        ? numberedRead(text) : text
      const state = {status: text === undefined ? "error" : "completed", input: calls.get(part.id), output}
      run.observe(part.name, state)
      parts.push({type:"tool", tool:part.name, state})
      results.push({part, state, output})
    }
    return {info:{role}, parts}
  })
  await hooks[messagesHook]({}, {messages:adapted})
  for (const {part, state, output} of results) {
    if (state.output !== output) part.result = {...part.result, value:state.output}
  }
  return run.pause()
}

export default {
  id: "slopgate",
  async setup(ctx) {
    const {location,session}=ctx
    // A scoped session is explicitly selected by the launching user.
    if(process.env.SLOPGATE_SCOPED_TASK){
      const {setupScoped}=await import("./scoped.js")
      const task=JSON.parse(process.env.SLOPGATE_SCOPED_TASK)
      const dir=process.env.SLOPGATE_SCOPED_REPORT
      if(!dir)return setupScoped(ctx,task)
      const {writeFileSync}=await import("node:fs")
      const {join}=await import("node:path")
      let seq=0
      return setupScoped(ctx,task,{observe(name,state){
        if(name!=="status")return
        // Launcher-owned, single-run directory. No raw source, tests or replies.
        writeFileSync(join(dir,String(++seq).padStart(6,"0")+".json"),JSON.stringify(state),
          {flag:"wx",mode:0o600})
      }})
    }
    const context = {directory:location.directory}
    const general = await SlopGate(context)
    const repair = await Repair(context)
    await session.hook("context", async ({agent, tools, system, messages}) => {
      if (!tools.slopgate_inspect) return
      const planning = agent === "plan"
      const fixing = !planning && tools.slopgate_begin_task?.input?.required?.includes("argv")
      const pause = await transform(messages, fixing ? repair : general)
      if (pause && tools[pause]) {
        // Only this model step. A different tool result or user turn resets it.
        delete tools[pause]
        const next = planning ? "Summarize the findings and remaining uncertainty."
          : "Use the evidence to address the request or explain the specific blocker."
        system.push({type:"text", text:`Repeated reads detected. ${pause} is paused for this step. Stop scanning. ${next} If a specific fact is missing, use a targeted search. Do not restart the scan with another reader.`})
        return
      }
      const hints = []
      if (planning) {
        hints.push("Stay read-only. For SlopGate use only slopgate_inspect, slopgate_repo_map and slopgate_impact when available.")
      }
      if (tools.slopgate_repo_map) {
        hints.push("If the relevant files are unknown, use one focused slopgate_repo_map or a targeted search.")
      }
      if (fixing) {
        await repair[systemHook]({}, {system:hints})
      } else {
        hints.push("Use slopgate_inspect with a relative path for a specific symbol or edit hash. Group related files with also. Avoid walking a file range by range or re-reading unchanged code.")
        if (agent === "build" && tools.slopgate_begin_task && tools.slopgate_patch_exact) {
          hints.push("For multi-file changes start with slopgate_begin_task with read. For slopgate_patch_exact replacements use path, expected_hash, search and replace. Report verification only from actual results.")
        }
      }
      system.push({type:"text", text:hints.join(" ")})
    })
  },
}
