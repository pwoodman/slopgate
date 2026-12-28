// Optional, review-only transformations for ordered collections of pairs.
// A contract can select a rule, never supply executable text. Use identifiers
// from simple, complete statements and keep all edits inside one class.
function changes(rows,range,field,contract){
  const {line,end}=range
  const body=rows.slice(line-1,end)
  const indent=body[0].match(/^ +/)?.[0]
  if(!indent||body.some(s=>!s.startsWith(indent)||s.length>200))return []
  const local=body.map(s=>s.slice(indent.length))
  const edits=[]
  const edit=(start,last,body)=>edits.push({line:line+start,...(last>start?{end:line+last}:{}),body})
  for(const [i,s] of local.entries()){
    const next=local[i+1]?.trim()
    // Materialize a sorted view instead of reordering the backing list.
    const sort=s.match(/^( *)(self\.\w+)\.sort\((key=lambda (\w+): \4\[(\d)\](?:, reverse=(True|False))?)\)$/)
    if(sort&&sort[2]===field&&next){
      if(/^return (tuple|list)\(\w+ for \w+, \w+ in self\.\w+\)$/.test(next)&&
         next.endsWith(" in "+field+")")&&/\b(?:without (?:mutat\w*|changing)|read.only|nonmutating)\b/i.test(contract)){
        edit(i,i+1,next.replace(" in "+field+")"," in sorted("+field+", "+sort[3]+"))"))
      }
      // min and max return the first tied index. Popping that index
      // preserves the relative order of all surviving elements.
      const pop=next.match(/^return (self\.\w+)\.pop\((0?)\)(\[\d\])?$/)
      if(pop&&pop[1]===field&&/\b(?:oldest|earliest|first inserted) first\b/i.test(contract)){
        const highest=(sort[6]==="True")===(pop[2]==="0")
        if(!(highest?/\b(?:highest|largest|greatest)\b/i:/\b(?:lowest|smallest|least)\b/i).test(contract))continue
        const index=(highest?"max":"min")+"(range(len("+field+")), key=lambda i: "+field+"[i]["+sort[5]+"])"
        edit(i,i+1,"return "+field+".pop("+index+")"+(pop[3]??""))
      }
    }
    const view=s.match(/^return (tuple|list)\(sorted\((\w+ for \w+, \w+ in (self\.\w+))\)\)$/)
    if(view&&view[3]===field&&/\b(?:arrival|insertion) order\b/i.test(contract))
      edit(i,i,"return "+view[1]+"("+view[2]+")")

    // Move a duplicate check ahead of the append. Only support an
    // unconditional exception and a side-effect-free key comparison.
    const push=s.match(/^(self\.\w+)\.append\(\((\w+), (\w+)\)\)$/)
    const count=next?.match(/^if self\.\w+\(\)\.count\((\w+)\) > 1:$/)
    const fail=local[i+2]?.match(/^    raise ((?:Key|Value)Error)\((\w+)\)$/)
    if(push&&push[1]===field&&count&&fail&&push[2]===count[1]&&push[2]===fail[2]&&
       /\bduplicate\w*\b/i.test(contract)&&contract.includes(fail[1])&&/\b(?:unchanged|without mutation)\b/i.test(contract)){
      edit(i,i+2,"if any(pair[0] == "+push[2]+" for pair in "+field+"):\n"+local[i+2]+"\n"+s)
    }
    // A lookup that returns only on a match can silently fall through.
    const loop=s.match(/^for (\w+), (\w+) in enumerate\((self\.\w+)\):$/)
    const guard=next?.match(/^if (\w+)\[0\] == (\w+):$/)
    if(loop&&loop[3]===field&&guard&&guard[1]===loop[2]&&i+3===local.length&&
       local[i+2]==="        return "+field+".pop("+loop[1]+")[1]"&&
       contract.includes("KeyError("+guard[2]+")")&&contract.includes(range.symbol.split(".").pop()+"(")){
      edit(i,i+2,local.slice(i).join("\n")+"\nraise KeyError("+guard[2]+")")
    }
    // Removing and appending on update loses insertion precedence. Return
    // the previous value immediately, leaving the new-key path intact.
    const scan=s.match(/^for (\w+) in (self\.\w+):$/)
    if(scan&&scan[2]===field&&guard&&guard[1]===scan[1]&&
       /\b(?:replac\w*|updat\w*)\b[^.\n]{0,70}\b(?:retain\w*|preserv\w*|keep\w*)\b/i.test(contract)){
      const add=local[i+5]?.match(/^(self\.\w+)\.append\(\((\w+), (\w+)\)\)$/)
      const prev=local[i+3]?.match(/^        (\w+) = (\w+)\[1\]$/)
      if(!add||add[1]!==field||add[2]!==guard[2]||!prev||prev[2]!==scan[1]||
         local[i+2]!=="        "+field+".remove("+scan[1]+")"||local[i+4]!=="        break"||
         local[i+6]!=="return "+prev[1]||local.some(s=>/\bposition\b/.test(s)))continue
      edit(i,i+4,"for position, "+scan[1]+" in enumerate("+field+"):\n"+local[i+1]+
        "\n        "+field+"[position] = ("+add[2]+", "+add[3]+")\n        return "+scan[1]+"[1]")
    }
  }
  return edits
}

export function orderedEdits(rows,ranges,contract,focus){
  if(contract.length>12000||rows.length>320||ranges.size>24||
     !/\b(?:arrival|insertion)\b/i.test(contract))return
  const owner=focus.method.split(".")[0]
  const members=[...ranges.values()].filter(r=>r.symbol.startsWith(owner+"."))
  const init=members.find(r=>r.symbol===owner+".__init__")
  if(!init)return
  const lists=rows.slice(init.line-1,init.end).map(s=>s.trim().match(/^(self\.\w+) = \[\]$/)?.[1]).filter(Boolean)
  if(lists.length!==1)return
  const edits=members.flatMap(r=>changes(rows,r,lists[0],contract))
  const target=ranges.get(focus.method)
  if(edits.length&&edits.length<=6&&edits.some(e=>e.line>=target.line&&e.line<=target.end))return edits
}
