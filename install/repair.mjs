import {Repair as recovery} from "./repair-recovery.mjs"

export const Repair = async context => {
  const hooks = await recovery(context)
  const event = "experimental.chat.system.transform"
  return {
    ...hooks,
    [event]: async (input, output) => {
      await hooks[event](input, output)
      output.system.push("Before writing fixtures, inspect the existing public tests and relevant imported project helpers once. Match stored data to its established format. Inputs may need normalization that existing records already have.")
    },
  }
}
