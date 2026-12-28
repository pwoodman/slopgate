// A public failure may rank existing methods only. Source text supplies all
// proposed code. A proposal still needs explicit selection and staged tests.
export function divergence(trace){
  const rows=String(trace??"").split(/\r?\n/).filter(s=>/\b(?:result|state) after .* expected .*?, observed /.test(s))
  if(!rows.length)return ""
  const step=s=>Number(s.match(/\| Step (\d+)\b/)?.[1]??Infinity)
  return rows.sort((a,b)=>step(a)-step(b))[0].trim().slice(0,900)
}

export function statePath(rows,ranges,trace){
  const fail=divergence(trace)||String(trace??"")
  const method=fail.match(/\| Operation (\w+\.\w+)\b/)?.[1]??
    fail.match(/\| Call (\w+\.\w+) at test line \d+/)?.[1]
  if(!ranges.has(method))return ""
  const cls=method.split(".")[0]
  const last=fail.match(/\| (?:Last state change|Observed) (\w+\.\w+)\b/)?.[1]
  const fields=new Map()
  for(const [symbol,range] of ranges){
    if(!symbol.startsWith(cls+".")||symbol.endsWith(".__init__"))continue
    for(let i=range.line;i<=range.end;i++){
      const text=rows[i-1]?.split("#")[0]??""
      for(const m of text.matchAll(/\bself\.(\w+)\b/g)){
        const tail=text.slice(m.index+m[0].length)
        const write=/^\s*(?:\[[^\]]+\]\s*)?(?:[-+*/]?=(?!=)|\.(?:pop|append|insert|add|update|discard|remove|clear|extend|sort|reverse)\s*\()/.test(tail)
        if(!fields.has(m[1]))fields.set(m[1],{users:new Set(),writers:new Map()})
        const f=fields.get(m[1])
        f.users.add(symbol)
        if(write)f.writers.set(symbol,i)
      }
    }
  }
  const notes=[]
  for(const [field,f] of fields){
    if(!f.users.has(method)||!f.writers.size)continue
    const writers=[...f.writers].sort(([a],[b])=>Number(b===last)-Number(a===last))
    const targets=writers.filter(([owner])=>owner!==method).slice(0,3)
    if(targets.length)notes.push("Check self."+field+" before "+method+" in "+
      targets.map(([k,i])=>k+" line "+i).join(", ")+". Bundle dependent changes with also.")
  }
  if(last&&ranges.has(last)&&last.startsWith(cls+"."))notes.unshift("Last reported state change in "+last+".")
  return notes.slice(0,3).join("\n").slice(0,460)
}

// Restrict swaps to adjacent fail-fast guards in the same exact method.
// Never synthesize conditions, exception types or values from a traceback.
export function guardPlan(rows,ranges,trace){
  const fail=divergence(trace)
  const method=fail.match(/\| Operation (\w+\.\w+)\b/)?.[1]
  const range=ranges.get(method)
  const types=fail.match(/expected \('raise', <class '(\w+)'>, .*?\), observed \('raise', <class '(\w+)'>,/)
  if(!range||!types||types[1]===types[2])return
  const matches=[]
  function guard(index){
    const start=rows[index]?.match(/^( +)if ([^:#;]+):\s*(.*)$/)
    if(!start||!/^[(\w. )<>=!+-]+$/.test(start[2])||/\w\s*\(/.test(start[2]))return
    const indent=start[1]
    const stop=index+(start[3]?0:1)
    if(stop>=range.end)return
    if(stop!==index&&!rows[stop]?.startsWith(indent+" "))return
    const name=(start[3]||rows[stop]?.trim())?.match(/^raise (\w+)(?:\([^;#]*\))?$/)?.[1]
    if(!name)return
    return {name,indent,stop,lines:rows.slice(index,stop+1).map(line=>line.slice(indent.length))}
  }
  for(let i=range.line-1;i<range.end;i++){
    const a=guard(i)
    if(a?.name!==types[2])continue
    const b=guard(a.stop+1)
    if(!b||b.name!==types[1]||a.indent!==b.indent)continue
    matches.push({symbol:method,line:i+1,end:b.stop+1,body:[...b.lines,...a.lines].join("\n")})
  }
  return matches.length===1?matches:undefined
}
