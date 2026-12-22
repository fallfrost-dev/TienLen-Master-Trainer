// Run from repo root. Pass a previous wasm path with --baseline for comparison.
import fs from 'node:fs'
import assert from 'node:assert/strict'
const baseline = process.argv[2] === '--baseline'
const wasm = await WebAssembly.compile(fs.readFileSync(baseline ? process.argv[3] : 'web/public/wasm/tienlen_wasm.wasm'))
let w
function read(p) {
  const buf = Buffer.from(w.memory.buffer)
  const result = JSON.parse(buf.toString('utf8', p+4, p+4+buf.readUInt32LE(p)))
  if(result.error) throw Error(result.error)
  return result
}
function call(method,data,...args) {
  const b=Buffer.from(JSON.stringify(data)), p=w.alloc(b.length)
  new Uint8Array(w.memory.buffer,p,b.length).set(b)
  const result=read(w[method](...args,p,b.length))
  w.dealloc(p,b.length)
  return result
}
const binary={}, levels=[], balance=[]
for(let memoryLevel=1; memoryLevel<=5; memoryLevel++) {
  const counts={}
  for(let game=0; game<160; game++) {
    const seed=game%80+1
    let rand=seed
    w=new WebAssembly.Instance(wasm,{env:{budget_expired:()=>0}}).exports
    const {sessionId:id}=call('table_create_session',{seed,memoryLevel,tacticalBalance:balance,
      assistanceMode:'CombatStandard',cadence:'Standard',ruleConfig:{gameMode:'NhatNhiBaBet'}})
    let report
    for(let i=0;i<155&&!report;i++) {
      let action
      for(let seat=0;seat<4;seat++) {
        const {legalActions:moves}=read(w.table_project_ai_view(id,seat))
        if(!moves.length) continue
        rand=(Math.imul(rand,1664525)+1013904223)>>>0
        action=moves[game<80?0:Math.floor(rand/4294967296*moves.length)]
        break
      }
      assert(action)
      const r=call('table_apply_action',{action},id)
      const q=r.triggeredProbe
      if(q) {
        assert(!q.expected && !q.payload.accepted && !q.payload.confidence)
        call('table_submit_probe',{probeId:q.probeId,answer:null,latencyMs:15000,timedOut:true},id)
      }
      report=r.terminal?.forensicReport
    }
    assert(report && report.probeAudits.length<=2)
    for(const {probe:{payload:p,expected:e}} of report.probeAudits) {
      if(!baseline) assert(p.type==='Tactical' && p.code>=1 && p.code<=9)
      const key=p.code??p.target?.kind.type??(p.numPairs?'pairs'+p.numPairs:p.type)
      counts[key]=(counts[key]??0)+1
      if(p.code===5 || e.type==='Bool') {
        const yes=p.code===5?e.count===1:e.value
        const pair=binary[key]??=[0,0]
        pair[Number(yes)]++
        balance.push(yes)
        if(balance.length>20) balance.shift()
      }
    }
  }
  levels.push(counts)
}
const majority=Object.values(binary).reduce((v,x)=>v+Math.max(...x),0)
const total=Object.values(binary).flat().reduce((v,x)=>v+x,0)
const basic=levels.slice(2).map(c=>((c[1]??0)+(c[2]??0))/Object.values(c).reduce((v,x)=>v+x,0))
console.log(JSON.stringify({levels,binary,majority,total,blind:majority/total,basic},null,2))
if(!baseline) {
  const share=levels[4][9]/Object.values(levels[4]).reduce((v,x)=>v+x,0)
  assert(share>=0.15 && share<=0.25, "T09 share "+share)
  assert(total>0 && majority/total<0.58)
  assert(basic.every(x=>x<=0.30))
  for(let code=1;code<=9;code++) assert(levels.some(c=>c[code]>0),'Missing T'+code)
}
