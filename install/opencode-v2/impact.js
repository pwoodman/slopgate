// Keep one version per explicitly selected file. Never cache source or receipts.
export function graphCache(){
  const files=new Map()
  return (path,page)=>{
    const hash=page.expected_hash
    if(files.get(path)?.hash===hash && hash)return files.get(path)
    const prefix=path.replace(/\.py$/,"").replace(/\/__init__$/,"").replaceAll("/",".")+"."
    const nodes=new Map()
    for(const name of page.functions??[]){
      // A duplicate definition cannot be resolved by spelling.
      nodes.set(name,nodes.has(name)?null:{path,name,id:prefix+name,calls:[]})
    }
    for(const edge of page.call_graph?.edges??[]){
      nodes.get(edge.from)?.calls.push({to:edge.to,line:edge.line})
    }
    const result={hash,path,nodes,ranges:page.body_ranges??[],native:!!page.call_graph,partial:!!page.call_graph?.partial}
    files.set(path,result)
    return result
  }
}

// Search from the check, including non-editable helpers. Stop at the nearest
// member of the requested set (all editable functions, or the actual edit).
function shortest(roots,edges,wanted){
  const seen=new Set(roots),queue=[...seen].map(name=>[name])
  for(const path of queue){
    const name=path.at(-1)
    if(wanted.has(name))return path
    if(path.length>=4)continue
    for(const next of edges.get(name)??[]){
      if(seen.has(next))continue
      seen.add(next)
      queue.push([...path,next])
    }
  }
  return null
}

export function impact(notes,target,caller,helpers){
  const files=[target,caller,...helpers]
  const byId=new Map()
  for(const file of files){
    for(const node of file.nodes.values()){
      if(node)byId.set(node.id,byId.has(node.id)?null:node)
    }
  }
  const edges=new Map()
  for(const node of byId.values()){
    if(node)edges.set(node,node.calls.map(c=>byId.get(c.to)).filter(Boolean))
  }
  const local=new Map((notes.dependencies??[]).map(d=>[d.symbol,(d.calls??[]).map(c=>c.symbol)]))
  const checks=[...(notes.contracts??[])]
  // Older symbol probes know the call line but do not return the name of
  // its owner. Only infer a possible check for a single, unambiguous body.
  if(!caller.native&&notes.symbol&&target.nodes.get(notes.symbol)){
    for(const site of notes.possible_callers??[]){
      if(site.path!==caller.path)continue
      const owners=caller.ranges.filter(r=>r.line<=site.line&&site.line<=r.end)
      if(owners.length!==1)continue
      const name=owners[0].symbol
      if(!caller.nodes.get(name)||!name.split(".").pop().startsWith("test"))continue
      checks.push({case:name,line:site.line,symbols:[notes.symbol],site})
    }
  }
  const rank=c=>c.at_failure?0:c.reported_pass?1:c.in_traceback?2:3
  function select(wanted){
    const destinations=new Set([...wanted.keys()].map(k=>target.nodes.get(k)).filter(Boolean))
    const rows=checks.map(c=>({...c,rank:rank(c),path:shortest(c.symbols??[],local,wanted)}))
    for(const test of caller.nodes.values()){
      if(!test||byId.get(test.id)!==test)continue
      const matching=rows.filter(c=>c.case===test.name)
      if(!matching.length&&!test.name.split(".").pop().startsWith("test"))continue
      const path=shortest(edges.get(test)??[],edges,destinations)
      if(!path)continue
      const line=test.calls.find(c=>byId.get(c.to)===path[0]).line
      const names=path.map(n=>target.nodes.get(n.name)===n?n.name:n.id)
      const row=matching.find(c=>c.line===line)
      if(row)row.path=names
      else if(!matching.some(c=>c.path))rows.push({case:test.name,line,path:names,rank:3})
    }
    return rows.sort((a,b)=>a.rank-b.rank||Number(!!b.path)-Number(!!a.path)||
      (a.path?.length??0)-(b.path?.length??0))
  }
  return {select,local,partial:files.some(f=>f.partial)||notes.truncated}
}

export function hintRows(links,partial,budget){
  if(!links.size)return ""
  const header="Static hints (possible links)"
  const rows=[]
  let left=budget-header.length-" [partial]".length
  for(const text of links){
    if(rows.length===7||left<2)break
    const size=Math.min(160,left-1)
    const row=text.length<=size?text:text.slice(0,size-1)+"…"
    if(row.length<text.length)partial=true
    rows.push(row)
    left-=row.length+1
  }
  return header+(partial||links.size>rows.length?" [partial]":"")+"\n"+rows.join("\n")
}
