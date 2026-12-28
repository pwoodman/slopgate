import {Repair as base} from "./repair-base.mjs"
import {warnOnRepeat} from "./loop.mjs"

export const Repair = async context => {
  const hooks = await base(context)
  const event = "experimental.chat.messages.transform"
  return {
    ...hooks,
    "experimental.chat.system.transform": async (input, output) => {
      await hooks["experimental.chat.system.transform"](input, output)
      output.system.push("Derive expected values from the request independently of the implementation. Distinguish valid zero, empty and missing inputs. Exercise each boundary in isolation. Never change expected behavior just to pass.")
    },
    [event]: async (input, output) => {
      await hooks[event](input,output)
      warnOnRepeat(output.messages)
    },
  }
}
