const {test}=require('node:test')
const assert=require('node:assert/strict')
const {explicitlyFree}=require('./puter_calibrate.cjs')

test('free selection requires tool support, the free suffix and explicit zero prices',()=>{
  const model={puterId:'openrouter:example/model:free',tool_call:true,input_cost_key:'prompt',
    output_cost_key:'completion',costs:{prompt:0,completion:'0'}}
  assert.equal(explicitlyFree(model),true)
  for(const bad of [{...model,puterId:'openrouter:example/model'}, {...model,tool_call:false},
    {...model,costs:{prompt:null,completion:0}}, {...model,costs:{prompt:0}},
    {...model,costs:{prompt:0,completion:0.01}}, {...model,costs:{prompt:'',completion:0}}])
    assert.equal(explicitlyFree(bad),false)
})
