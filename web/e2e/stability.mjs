// From repo root, node web/e2e/stability.mjs webkit (or chromium, node).
import fs from 'node:fs'
import {webkit,chromium,devices} from '@playwright/test'
import assert from 'node:assert/strict'
async function simulate(bytes) {
const wasm=await WebAssembly.compile(new Uint8Array(bytes))
const assert=value=>{if(!value)throw Error('WASM invariant failed')}
function decode(module,p){
  const buffer=module.memory.buffer
  return JSON.parse(new TextDecoder().decode(new Uint8Array(buffer,p+4,new DataView(buffer).getUint32(p,true))))
}
let w
function read(p) {
  const result = decode(w,p)
  if(result.error) throw Error(result.error)
  return result
}
function call(method,data,...args) {
  const b=new TextEncoder().encode(JSON.stringify(data)), p=w.alloc(b.length)
  new Uint8Array(w.memory.buffer,p,b.length).set(b)
  const result=read(w[method](...args,p,b.length))
  w.dealloc(p,b.length)
  return result
}

let deadline=Infinity, stops=0
const env={budget_expired(){if(performance.now()>=deadline){stops++;return 1}return 0}}
w=new WebAssembly.Instance(wasm,{env}).exports
const ai=new WebAssembly.Instance(wasm,{env}).exports
function choose(view,seat) {
  const b=new TextEncoder().encode(JSON.stringify({...view,mobile:true})),p=ai.alloc(b.length)
  new Uint8Array(ai.memory.buffer,p,b.length).set(b)
  const begin=performance.now()
  deadline=begin+600
  const addr=ai.ai_choose_action_json(p,b.length,450,[2,0,2,1][seat])
  const result=decode(ai,addr)
  ai.dealloc(p,b.length)
  times.push(performance.now()-begin)
  return result.action
}
const memory=[], reviews=[],times=[]
let seed=9000
while(memory.length<50){
  const {sessionId:id,snapshot}=call('table_create_session',{seed:++seed,arena:true,
    memoryLevel:3,assistanceMode:'CombatStandard',cadence:'Standard',ruleConfig:{gameMode:'NhatNhiBaBet'}})
  if(snapshot.engineStatus==='Terminal')continue
  assert(decode(w,w.analyze_game(id)).error)
  let done=false
  for(let i=0;i<180&&!done;i++){
    let action,actor
    for(let seat=0;seat<4;seat++){
      const view=read(w.table_project_ai_view(id,seat))
      if(!view.legalActions.length)continue
      actor=seat
      action=seat===0?view.legalActions[0]:choose(view,seat)
      break
    }
    assert(action)
    const step=call('table_apply_action',{action},id)
    assert(!step.triggeredProbe)
    done=!!step.terminal
    if(!done&&actor===0)w.scan_latest(id)
  }
  assert(done)
  const start=performance.now()
  const {turns}=read(w.analyze_game(id))
  reviews.push(performance.now()-start)
  assert(turns.filter(t=>t.deep).length<=3)
  for (const rand of [0,seed]) if(turns.length){
    const i=turns.length-1
    const r=read(w.table_replay(id,i,rand))
    assert(r.snapshot.myHand===turns[i].view.myHand)
    assert(JSON.stringify(r.snapshot.public)===JSON.stringify(turns[i].view.public))
    assert(r.snapshot.fullDealHands===null)
  }
  memory.push([w.memory.buffer.byteLength,ai.memory.buffer.byteLength])
  if(memory.length%10===0)console.log(JSON.stringify([memory.length,memory.at(-1),reviews.at(-1)]))
}
reviews.sort((a,b)=>a-b)
return {memory,median:reviews[24],p95:reviews[47],max:reviews.at(-1),over:reviews.filter(t=>t>=1500).length,
  decisions:times.length,maxTurn:Math.max(...times),stops,allocations:[...new Set(memory.map(x=>JSON.stringify(x)))]}

}
const bytes=fs.readFileSync('web/public/wasm/tienlen_wasm.wasm')
const mode=process.argv[2]??'webkit'
const browser=mode==='node'?null:await ({webkit,chromium})[mode].launch()
try{
 const page=await browser?.newPage(devices['iPhone 13'])
 page?.on('console',msg=>console.log(msg.text()))
 const {memory,...stats}=page?await page.evaluate(simulate,Array.from(bytes)):await simulate(bytes)
 console.log(mode,stats)
 assert.equal(memory.length,50)
 assert.deepEqual(memory[49],memory[39])
}finally{await browser?.close()}
