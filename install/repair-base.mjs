import {SlopGate} from "./slopgate.mjs"

// Only the repair launcher selects this plugin. Native tools and permissions stay intact.
export const Repair = async context => ({
  ...await SlopGate(context),
  "experimental.chat.system.transform": async (_, output) => {
    output.system.push("For a Python bug fix with a known source file, existing regression file and approved test command, use slopgate_begin_task first to read both. Use slopgate_patch_exact with argv on tests, then source with finish=true. Check the receipt. Report unverified work. Use native tools for unrelated tasks.")
  },
})
