import path from "node:path"

// This benchmark never permits shell commands or edits outside its sole source file.
export default {id:"catalog-guard",async setup(ctx){
  const root=ctx.location.directory
  const allowed=new Set(["read","edit","write","slopgate_inspect","slopgate_patch_exact"])
  await ctx.tool.hook("execute.before",e=>{
    if(!allowed.has(e.tool))throw Error("Only the benchmark source file is available.")
    const input=e.input??{}
    const name=input.path??input.filePath
    if(typeof name!=="string"||path.resolve(root,name)!==path.resolve(root,"solution.py"))
      throw Error("Only solution.py is in scope.")
    if(e.tool==="slopgate_patch_exact"&&
       (input.also!==undefined||input.run!==undefined||input.verify!==undefined||input.finish!==undefined||input.scoped!==undefined))
      throw Error("Use a single file edit without commands.")
  })
  await ctx.session.hook("context",async e=>{
    if(e.agent!=="build")return
    for(const key of Object.keys(e.tools))if(!allowed.has(key))delete e.tools[key]
  })
}}
