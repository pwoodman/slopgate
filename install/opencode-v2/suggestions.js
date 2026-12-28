// Deliberately small Python subset. Interpret only literal test inputs and
// simple pure expressions. Never execute source or take code from test output.
const integer = v => Number.isSafeInteger(v)
const sequence = v => typeof v==="string" || Array.isArray(v)
const same = (a,b) => Array.isArray(a) && Array.isArray(b)
  ? a.length===b.length && a.every((v,i)=>same(v,b[i])) : a===b
function requireValue(ok){ if(!ok)throw Error("Unsupported expression") }
function tokens(s){
  requireValue(s.length<=320)
  const pattern=/\s*([A-Za-z_]\w*|0|[1-9]\d*|'[^'\\\r\n]*'|"[^"\\\r\n]*"|>=|<=|==|!=|\/\/|[()[\].,:+*%<>-])/y
  const result=[]
  for(let pos=0;pos<s.length;){
    pattern.lastIndex=pos
    const m=pattern.exec(s)
    requireValue(m && result.length<64)
    result.push(m[1])
    pos=pattern.lastIndex
  }
  return result
}
function cursor(list){
  let i=0
  return {
    peek:()=>list[i],
    take:()=>list[i++],
    eat:t=>list[i]===t && (++i>0),
    expect(t){requireValue(this.eat(t))},
    end(){requireValue(i===list.length)}
  }
}
function literal(c,allowList=true){
  const x=c.take()
  if(x==="True"||x==="False")return x==="True"
  if(x==="None")return null
  if(x==="["&&allowList){
    const values=[]
    while(!c.eat("]")){
      values.push(literal(c,false))
      if(!c.eat(",")){c.expect("]");break}
    }
    return values
  }
  if(/^['"]/.test(x))return x.slice(1,-1)
  const n=x==="-"?c.take():x
  requireValue(/^\d+$/.test(n) && integer(Number(n)))
  return Number(n)*(x==="-"?-1:1)
}
function observations(caller,name,arity){
  const examples=new Map()
  for(const row of caller.split("\n")){
    const m=row.trim().match(/^self\.assertEqual\((.*)\)$/)
    if(!m || !m[1].trimStart().startsWith(name+"("))continue
    const c=cursor(tokens(m[1].trim()))
    c.expect(name)
    c.expect("(")
    const args=[]
    while(!c.eat(")")){
      args.push(literal(c))
      if(!c.eat(",")){c.expect(")");break}
    }
    c.expect(",")
    const expected=literal(c)
    c.end()
    const key=JSON.stringify(args)
    requireValue(args.length===arity && (!examples.has(key)||same(expected,examples.get(key).expected)))
    examples.set(key,{args,expected})
    requireValue(examples.size<=16)
  }
  requireValue(examples.size>=2)
  return [...examples.values()]
}
const comparisons=["==","!=","<","<=",">",">="]
const arithmetic=["+","-","*","//","%"]
const precedence=[["or"],["and"],comparisons,["+","-"],["*","//","%"]]
function binary(op,a,b){
  if(op==="and"||op==="or"){
    requireValue(typeof a==="boolean"&&typeof b==="boolean")
    return op==="and"?a&&b:a||b
  }
  if(op==="=="||op==="!="){
    requireValue(typeof a===typeof b)
    return same(a,b)===(op==="==")
  }
  requireValue(integer(a)&&integer(b))
  if(op==="<")return a<b
  if(op===">")return a>b
  if(op==="<=")return a<=b
  if(op===">=")return a>=b
  const n=op==="+"?a+b:op==="-"?a-b:op==="*"?a*b:op==="//"?Math.floor(a/b):a-Math.floor(a/b)*b
  requireValue(integer(n))
  return n
}
// Fixed allowlist. No property lookup or dynamic dispatch on caller values.
const builtins=["min","max","len","sum","abs","sorted"]
function builtin(name,values){
  requireValue(values.length>0)
  const [first]=values
  if(name==="abs"||name==="len"){
    requireValue(values.length===1&&(name==="abs"?integer(first):sequence(first)))
    return name==="abs"?Math.abs(first):first.length
  }
  const oneList=values.length===1&&Array.isArray(first)
  const items=oneList?first:values
  requireValue(items.every(integer))
  if(name==="sum"||name==="sorted"){
    requireValue(oneList)
    return name==="sum"?items.reduce((a,b)=>binary("+",a,b),0):[...items].sort((a,b)=>a-b)
  }
  requireValue(items.length>0&&(oneList||values.length>=2))
  return name==="min"?Math.min(...items):Math.max(...items)
}
function expression(list,env){
  const c=cursor(list)
  function atom(){
    if(c.eat("-")){
      const v=atom()
      requireValue(integer(v))
      return -v
    }
    let v
    if(c.eat("(")){
      v=parse(0)
      c.expect(")")
    }else if(env.has(c.peek()))v=env.get(c.take())
    else if(builtins.includes(c.peek())){
      const name=c.take(),args=[]
      c.expect("(")
      do{args.push(parse(0))}while(c.eat(","))
      c.expect(")")
      v=builtin(name,args)
    }else v=literal(c,false)
    while(c.peek()==="."||c.peek()==="["){
      requireValue(sequence(v)&&v.length<=320)
      if(c.eat(".")){
        const method=c.take()
        c.expect("(")
        requireValue(typeof v==="string")
        if(method==="split"){
          const sep=literal(c,false)
          requireValue(typeof sep==="string"&&sep.length)
          v=v.split(sep)
        }else if(method==="join"){
          const parts=env.get(c.take())
          requireValue(Array.isArray(parts)&&parts.every(x=>typeof x==="string")&&v.length<=8)
          v=parts.join(v)
        }else if(method==="replace"){
          const from=literal(c,false)
          c.expect(",")
          const to=literal(c,false)
          requireValue(typeof from==="string"&&from.length&&typeof to==="string"&&to.length<=8)
          v=v.split(from).join(to)
        }else{
          requireValue(["upper","lower","strip","lstrip","rstrip"].includes(method))
          v=method==="upper"?v.toUpperCase():method==="lower"?v.toLowerCase():
            method==="lstrip"?v.trimStart():method==="rstrip"?v.trimEnd():v.trim()
        }
        c.expect(")")
      }else{
        c.expect("[")
        const index=()=>{
          if([":","]"].includes(c.peek()))return undefined
          const n=parse(0)
          requireValue(integer(n))
          return n
        }
        const start=index()
        if(c.eat(":")){
          const stop=index()
          if(c.eat(":")){
            requireValue(start===undefined&&stop===undefined&&index()===-1)
            const rev=[...v].reverse()
            v=typeof v==="string"?rev.join(""):rev
          }else v=v.slice(start,stop)
        }else{
          requireValue(start!==undefined)
          v=v.at(start)
          requireValue(v!==undefined)
        }
        c.expect("]")
      }
    }
    return v
  }
  function parse(level){
    if(level===precedence.length)return atom()
    if(level===2&&c.eat("not")){
      const x=parse(level)
      requireValue(typeof x==="boolean")
      return !x
    }
    let a=parse(level+1)
    while(precedence[level].includes(c.peek())){
      a=binary(c.take(),a,parse(level+1))
      // Python chains comparisons differently from arithmetic.
      if(level===2)requireValue(!comparisons.includes(c.peek()))
    }
    return a
  }
  const result=parse(0)
  c.end()
  return result
}

function variants(row,args){
  const {text,parts}=row
  const out=new Set()
  const add=body=>{if(body!==text)out.add(body)}
  const prefix=row.condition?"if ":"return "
  const suffix=row.condition?":":""
  const expr=text.slice(prefix.length,suffix?-1:undefined)
  let pos=0
  for(const t of parts){
    const start=expr.indexOf(t,pos)
    pos=start+t.length
    const options=arithmetic.includes(t)?arithmetic:comparisons.includes(t)?
      (["==","!="].includes(t)?["==","!="]:comparisons):
      ["and","or"].includes(t)?["and","or"]:["lower","upper"].includes(t)?["lower","upper"]:
      ["lstrip","rstrip","strip"].includes(t)?["lstrip","rstrip","strip"]:
      ["min","max"].includes(t)?["min","max"]:["sum","len"].includes(t)?["sum","len"]:[]
    for(const op of options){
      if(op!==t)add(prefix+expr.slice(0,start)+op+expr.slice(pos)+suffix)
    }
  }
  if(parts.length===3&&parts[1]==="-")add(prefix+parts[2]+" - "+parts[0]+suffix)
  if(parts.length===1&&args.includes(expr))for(const a of args)add(prefix+a+suffix)
  if(/^-?[1-9]\d*$/.test(expr))add(prefix+(expr.startsWith("-")?expr.slice(1):"-"+expr)+suffix)
  const sub=expr.match(/^(.*)\[(-?\d+|(?:-?\w+)?:(?:-?\w+)?|::-1)\]$/)
  if(sub){
    const options=sub[2].includes(":")?["1:",":-1","::-1",sub[2].split(":").reverse().join(":")]:["0","-1","1"]
    for(const s of options)add(prefix+sub[1]+"["+s+"]"+suffix)
  }
  if(!row.condition){
    const offer=s=>add(prefix+s)
    // Keep transformations local to existing operands. Never substitute an
    // expected result, or materialize test data in a patch.
    const magnitude=expr.match(/^-?([a-zA-Z_]\w*(?: - [a-zA-Z_]\w*)?)$/)
    if(magnitude){
      offer("abs("+magnitude[1]+")")
      if(args.includes(expr))offer("not "+expr)
    }
    const division=expr.match(/^(\w+) \/\/ (\w+)( \* \w+)?$/)
    if(division){
      const [,a,b,rest=""]=division
      const rounded="("+a+" + "+b+" - 1) // "+b
      offer(rest?"("+rounded+")"+rest:rounded)
      if(/^[1-9]\d{0,3}$/.test(b))for(const d of [Number(b)-1,Number(b)+1]){
        if(d>0)offer(a+" // "+d+rest)
      }
    }
    const group=expr.match(/^(\w+ [+-] \w+)( (?:\*|\/\/|%) \w+)$/)
    if(group)offer("("+group[1]+")"+group[2])
    const sum=expr.match(/^abs\((\w+) \+ (\w+)\)$/)
    if(sum)offer("abs("+sum[1]+") + abs("+sum[2]+")")
    const extrema=expr.match(/^(min|max)\((\w+)\) - (min|max)\(\2\)$/)
    if(extrema)offer(expr.split(" - ").reverse().join(" - "))
    const index=expr.match(/^(\w+)\[(-?\d+)\]$/)
    if(index){
      offer(index[1]+"[-2]")
      offer(index[1]+"[len("+index[1]+") // 2]")
    }
    if(sub&&args.includes(sub[1])&&sub[2].includes(":")){
      for(const slice of [":1","-1:","1:-1"])offer(sub[1]+"["+slice+"]")
      offer("sorted("+sub[1]+")")
    }
    const inner=expr.match(/^(.*)\[(-?\d+)\](\.\w+\(\))$/)
    if(inner)for(const i of ["0","-1"])offer(inner[1]+"["+i+"]"+inner[3])
    const sep=expr.match(/^(['"])[ ,:_/|-]?\1(\.join\(\w+\))$/)
    const rep=expr.match(/^(\w+\.replace\(['"][^'"]+['"], )(['"])[ ,:_/|-]?\2\)$/)
    for(const ch of [""," ",",",":","_","/","|","-"]){
      if(sep)offer(sep[1]+ch+sep[1]+sep[2])
      if(rep)offer(rep[1]+rep[2]+ch+rep[2]+")")
    }
  }
  return [...out].map(body=>({line:row.line,body}))
}
function statement(line,text){
  const condition=text.startsWith("if ")&&text.endsWith(":")
  requireValue(condition||text.startsWith("return "))
  const parts=tokens(text.slice(condition?3:7,condition?-1:undefined).trim())
  return {line,text,condition,parts}
}

// Only propose an unambiguous, minimum-size edit with two distinct observations
// per edited site. Cross-check the entire function on all visible examples.
export function suggest(rows,range,caller){
  try{
    const {symbol,line,end}=range
    requireValue(end-line<=8 && line>=2 && caller.length<=24000)
    const header=rows[line-2].trimEnd().match(/^def ([A-Za-z_]\w*)\(([\w, ]+)\):$/)
    requireValue(header&&header[1]===symbol)
    const args=header[2].split(",").map(s=>s.trim())
    requireValue(args.length<=8 && args.every(a=>/^[A-Za-z_]\w*$/.test(a)))
    const cases=observations(caller,symbol,args.length)
    const program=[]
    const outer=rows[line-1].match(/^ +/)?.[0]
    requireValue(outer)
    for(let n=line;n<=end;n++){
      const s=rows[n-1]
      const row=statement(n,s.trim())
      const inside=program.at(-1)?.condition
      requireValue(inside?(!row.condition&&s.startsWith(outer+" ")):s.startsWith(outer+s.trimStart()))
      program.push(row)
    }
    requireValue(program.length%2===1 && program.every((r,i)=>r.condition===(i%2===0&&i<program.length-1)))
    function check(edits){
      const code=program.slice(),hits=code.map(()=>0)
      for(const e of edits)code[e.line-line]=statement(e.line,e.body)
      let matches=true
      for(const {args:values,expected} of cases){
        const env=new Map(args.map((a,i)=>[a,values[i]]))
        for(let i=0;i<code.length;i++){
          hits[i]++
          const v=expression(code[i].parts,env)
          if(!code[i].condition){
            if(!same(v,expected))matches=false
            break
          }
          requireValue(typeof v==="boolean")
          if(!v)i++
        }
      }
      return matches && edits.every(e=>hits[e.line-line]>=2)
    }
    if(check([]))return
    const choices=program.flatMap(r=>variants(r,args))
    // A pair of swapped constants or operands is a common branch error.
    if(program.length===3 && program[0].parts.length===1){
      for(const [row,other] of [[program[1],program[2]],[program[2],program[1]]]){
        if(other.text!==row.text && other.parts.length<=2 &&
           !choices.some(e=>e.line===row.line&&e.body===other.text))
          choices.push({line:row.line,body:other.text})
      }
    }
    let tried=0
    for(const size of [1,2]){
      let best
      for(let i=0;i<choices.length;i++){
        const pairs=size===1?[null]:choices.slice(i+1)
        for(const second of pairs){
          if(second&&choices[i].line===second.line)continue
          if(++tried>128)return
          const edits=second?[choices[i],second]:[choices[i]]
          try{if(!check(edits))continue}catch{continue}
          if(best)return
          best=edits
        }
      }
      if(best)return best
    }
  }catch{/* Unsupported syntax, unbounded input or inconsistent evidence. */}
}
