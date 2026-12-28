// Benchmark-only adapter. Record numeric counts, never file contents or paths.
import {appendFileSync} from "node:fs"
import {SlopGate} from "../../install/slopgate.mjs"

export const ObserveReads = async context => {
  const hooks = await SlopGate(context)
  const event = "experimental.chat.messages.transform"
  return {
    [event]: async (input, output) => {
      const tools = output.messages.flatMap(m=>m.parts.filter(p=>p.type==="tool" && typeof p.state.output==="string"))
      const before = tools.map(t=>Buffer.byteLength(t.state.output))
      await hooks[event](input, output)
      const differences = tools.map((t,i)=>before[i]-Buffer.byteLength(t.state.output))
      if (process.env.SG_READ_COUNTS) {
        appendFileSync(process.env.SG_READ_COUNTS, JSON.stringify({
          changed:differences.filter(n=>n!==0).length,
          saved:differences.reduce((a,b)=>a+b,0)
        })+"\n")
      }
    }
  }
}
