// Public test output is untrusted. Accept only bounded scalar observations
// for the inspected revision, with every line inside the named editable body.
const marker="SLOPGATE_EXAMPLES "
const scalar=v=>v===null||typeof v==="boolean"||Number.isSafeInteger(v)
const show=v=>v===null?"None":v===true?"True":v===false?"False":String(v)
const failed=r=>r.actual!==r.expected
const call=(symbol,r)=>symbol+"("+r.args.map(show).join(", ")+")"

export function readExamples(receipt,state){
  const records=new Map()
  const counts=new Map()
  for(const text of [receipt.stdout_preview,receipt.stderr_preview]){
    for(const line of String(text??"").split(/\r?\n/)){
      if(!line.startsWith(marker)||line.length>2048)continue
      let item
      try{item=JSON.parse(line.slice(marker.length))}catch{continue}
      const range=state.ranges.get(item?.symbol)
      if(!range)continue
      const inside=n=>Number.isInteger(n)&&n>=range.line&&n<=range.end
      if(item.hash!==state.page.expected_hash||records.has(item.symbol)||
          !Number.isInteger(item.count)||item.count<1||item.count>64||
          !Array.isArray(item.rows)||!item.rows.length||item.rows.length>Math.min(item.count,3)||
          !item.rows.every(r=>inside(r?.line)&&Array.isArray(r.path)&&r.path.length<=12&&r.path.every(inside)&&
            scalar(r.actual)&&scalar(r.expected)&&Array.isArray(r.args)&&r.args.length<=8&&r.args.every(scalar)))
        throw Error("Stale or invalid example trace for "+item.symbol+".")
      const rows=item.rows.map(({line,path,actual,expected,args})=>({line,path,actual,expected,args}))
      const first=rows.find(failed)
      if(first&&typeof item.candidate==="string"&&/^return [\w ()+*%!<>=-]{1,100}$/.test(item.candidate)&&
        /^\s*return\b/.test(state.rows[first.line-1]))first.candidate=item.candidate
      records.set(item.symbol,rows)
      counts.set(item.symbol,item.count)
    }
  }
  if(!records.size)throw Error("No matching example trace. Check the approved public suite and target version.")
  for(const [symbol,count] of state.exampleCounts??[]){
    if(counts.get(symbol)!==count)throw Error("Example coverage changed for "+symbol+".")
  }
  state.exampleCounts??=counts
  return records
}

function retry(first,body=first.candidate){
  return JSON.stringify({line:first.line,body})
}

export function exampleHint(records){
  if(!records)return ""
  for(const [symbol,rows] of records){
    const first=rows.find(failed)
    if(!first)continue
    const path=first.path.join(" -> ")
    const other=rows.find(r=>r.line===first.line&&r.expected!==first.expected)
    const passing=rows.find(r=>!failed(r)&&r.line!==first.line)
    return [
      "Counterexample: "+call(symbol,first)+" returned "+show(first.actual)+", expected "+show(first.expected)+".",
      "Executed lines "+path+". Returned at line "+first.line+".",
      other?"Same line: "+call(symbol,other)+" must return "+show(other.expected)+". Use the inputs.":"",
      passing?"Passing return at line "+passing.line+".":"",
      first.candidate?"Candidate matching the observed examples for patch_lines: "+retry(first):""
    ].filter(Boolean).join(" ").slice(0,440)
  }
  return ""
}

// A single literal replacement cannot change which branch led to that return.
// Wider edits may change control flow and must be checked by the suite.
export function guardReturn(records,rows,edits){
  if(!records||edits.length!==1)return
  const [{symbol,line,end=line,body}]=edits
  if(end!==line||!/^return\b/.test(body)||/[\r\n]/.test(body.trimEnd()))return
  const cases=records.get(symbol)
  const first=cases?.find(failed)
  const current=rows[line-1]
  if(first?.candidate&&first.line===line&&current.trim()===body.trim())
    throw Error("No change at line "+line+". Candidate matching the observed examples: "+retry(first))
  if(first&&first.line!==line&&/^\s*return\b/.test(rows[first.line-1])&&
     (/^\s*(?:if|elif)\b/.test(current)||(/^\s*return\b/.test(current)&&!first.path.includes(line)))){
    throw Error(call(symbol,first)+" returned at line "+first.line+". "+
      (first.candidate?"Check this retry: "+retry(first):
        "Check the branch boundary as well as the return. To change a condition, supply the full if or elif header ending in a colon."))
  }
  if(!/^\s*return\b/.test(current))return
  const literal=body.slice(6).trim().match(/^\(*\s*(None|True|False|[+-]?\s*(?:0[xX][\da-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|\d[\d_]*))\s*\)*\s*(?:#.*)?$/)?.[1]
  if(!literal)return
  const token=literal.replace(/[\s_]/g,"")
  const value=token==="True"?true:token==="False"?false:token==="None"?null:
    (token.startsWith("-")?-1:1)*Number(token.replace(/^[+-]/,""))
  const witness=cases?.find(r=>r.line===line&&r.expected!==value)
  if(witness)throw Error("Constant return rejected before save. "+call(symbol,witness)+" needs "+
    show(witness.expected)+" on line "+line+"."+(first?.candidate&&first.line===line?
      " Check this retry: "+retry(first):" Use an expression that works across the examples."))
}
