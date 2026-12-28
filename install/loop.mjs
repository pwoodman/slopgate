// Read only the active user turn. Never execute commands or infer a passing result.
const warning = "\nRepeated failed suite with no intervening edit. Stop rerunning. Compare the fixture and assertion against the contract and helper behavior. Fix the defect, or report the blocker without weakening tests."
const readers = new Set(["slopgate_inspect","slopgate_read_log","slopgate_diagnose","slopgate_check_callers","slopgate_repo_map","slopgate_impact","read"])
const prefix = /^(?:FAIL|UNVERIFIED)\b/

export function warnOnRepeat(messages) {
  let lastUser = messages.length - 1
  while (lastUser >= 0 && messages[lastUser].info?.role !== "user") lastUser--
  let signature, repeats = 0, latest
  for (let i = lastUser + 1; i < messages.length; i++) {
    for (const part of messages[i].parts) {
      if (part.type !== "tool") continue
      const {tool,state} = part
      if (readers.has(tool)) continue
      const text = state?.output
      if (tool !== "slopgate_run_smart" || state?.status !== "completed" ||
          !Array.isArray(state.input?.argv) || typeof text !== "string" || !prefix.test(text)) {
        signature = undefined
        repeats = 0
        latest = undefined
        continue
      }
      const firstLine = text.split("\n",1)[0].replace(/\blog_id=run-[\da-f]+\b/g,"log_id")
      const cause = text.match(/^(?:[\w.]+Error\b|error(?:\[E\d+\]| [A-Z]+\d+)?\s*:|EADDRINUSE\b|EACCES\b|ENOENT\b)[^\r\n]*/mi)?.[0]
      const key = JSON.stringify([state.input, firstLine, cause])
      repeats = key === signature ? repeats + 1 : 1
      signature = key
      latest = state
    }
  }
  if (repeats >= 2 && !latest.output.endsWith(warning)) latest.output += warning
}
