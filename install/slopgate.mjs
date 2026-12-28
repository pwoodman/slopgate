// In-memory prompt transform. Never read files, change permissions or persist source.
import path from "node:path"

function nativeRead(text) {
  const m = /^<path>([^\r\n]+)<\/path>\n<type>file<\/type>\n<content>\n([\s\S]+)\n\n\(End of file - total (\d+) lines\)\n<\/content>$/.exec(text)
  if (!m) return
  const lines = m[2].split("\n")
  if (lines.length !== Number(m[3])) return
  for (let i = 0; i < lines.length; i++) {
    const prefix = (i + 1) + ": "
    if (!lines[i].startsWith(prefix)) return
    lines[i] = lines[i].slice(prefix.length)
  }
  return {file:m[1], body:lines.join("\n")}
}

export const SlopGate = async ({directory}) => ({
  "experimental.chat.messages.transform": async (_, {messages}) => {
    const reads = new Map()
    for (const {parts, info} of messages) {
      if (info?.role === "user") reads.clear()
      for (const part of parts) {
        if (part.type !== "tool") continue
        const {tool, state} = part
        if (!["read", "sg_inspect", "slopgate_inspect"].includes(tool)) {
          reads.clear()
          continue
        }
        if (state.status !== "completed" || typeof state.output !== "string" || state.output.length > 100000) {
          reads.clear()
          continue
        }
        const text = state.output
        if (tool === "read") {
          const parsed = nativeRead(text)
          if (!parsed || !directory) {
            reads.clear()
            continue
          }
          const key = path.resolve(directory, parsed.file)
          const other = reads.get(key)
          if (other?.body === parsed.body) {
            state.output = other.mcp ? "Identical source already shown by inspect." : "Identical source already shown by read."
          } else {
            reads.set(key, parsed)
          }
          continue
        }
        // Keep the server's probe list with the version. Only strip this
        // metadata when exactly the advertised number of source rows precede it.
        const m = /^((?:EOF \([^\n]+\n)?([^\n]+):1-(\d+) expected_hash=(?:[0-9a-f]{64}|v[0-9a-f]{16}))\n([\s\S]+)$/.exec(text)
        let metadata = ""
        if (m && m[4].split("\n").length === Number(m[3]) + 1) {
          metadata = /\nsupported_probes=[a-z_]+(?:,[a-z_]+)*$/.exec(m[4])?.[0] ?? ""
          if (metadata) m[4] = m[4].slice(0, -metadata.length)
        }
        if (!m || m[4].split("\n").length !== Number(m[3]) || !directory) {
          reads.clear()
          continue
        }
        const key = path.resolve(directory, m[2])
        const prior = reads.get(key)
        if (prior && prior.body === m[4]) {
          state.output = m[1] + "\nIdentical source already shown." + metadata
        } else {
          reads.set(key,{body:m[4],mcp:true})
        }
      }
    }
  },
})
