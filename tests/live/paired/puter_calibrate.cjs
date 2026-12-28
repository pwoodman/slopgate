/* One free hosted tool-call calibration. Auth stays in memory, never in logs. */
const path = require('node:path')
const {writeFile} = require('node:fs/promises')
const {init,getAuthToken} = require(path.resolve(__dirname, '../../../target/puter-eval/node_modules/@heyputer/puter.js/src/init.cjs'))

function explicitlyFree(m){
  return typeof m.puterId === 'string' && m.puterId.endsWith(':free') &&
    m.tool_call === true && !!m.costs && !!m.input_cost_key && !!m.output_cost_key &&
    [m.costs[m.input_cost_key],m.costs[m.output_cost_key]].every(value =>
      (typeof value === 'number' || typeof value === 'string' && value.trim() !== '') && Number(value) === 0)
}

async function main(){
  const catalog = await init().ai.listModels('openrouter')
  const free = catalog.filter(explicitlyFree)
  if (!free.length) throw Error('No explicitly free tool-capable model with zero listed prices is available.')
  const model = free.find(m => m.puterId.includes('flint')) ?? free[0]
  console.log('Selected catalog-confirmed free tool-capable model:',model.puterId)
  let token = process.env.PUTER_AUTH_TOKEN
  if (!token){
    if (!process.argv.includes('--browser-login')) throw Error('Puter authentication is required; use --browser-login.')
    console.log('Opening Puter browser sign-in. Credentials remain in this process only.')
    const timeout = setTimeout(()=>{console.error('Puter sign-in timed out.');process.exit(2)},180000)
    token = await getAuthToken()
    clearTimeout(timeout)
  }
  const client = init(token)
  const tools=[{type:'function',function:{name:'echo',description:'Echo a value',parameters:{type:'object',
    properties:{value:{type:'string'}},required:['value'],additionalProperties:false}}}]
  const response=await client.ai.chat('Call the echo tool with value apple.',{
    model:model.puterId,provider:'openrouter',fallback:false,normalize:true,max_tokens:512,tools})
  const calls=response.message?.tool_calls??[]
  const correct=calls.length===1 && calls[0].function?.name==='echo' &&
    JSON.parse(calls[0].function.arguments).value==='apple'
  const result={model:model.puterId,provider:'openrouter',inputPrice:0,outputPrice:0,
    toolCalls:calls.length,correct,finishReason:response.finish_reason??null,
    usage:response.usage??null}
  await writeFile(path.resolve(__dirname,'../../../target/puter-eval/calibration.json'),JSON.stringify(result,null,2)+'\n')
  console.log('Calibration:',JSON.stringify(result))
  if(!correct)process.exitCode=1
}
module.exports={explicitlyFree}
if(require.main===module)main().catch(error=>{console.error('Puter calibration failed:',String(error.code??error.message??'unknown').slice(0,180));process.exitCode=2})
