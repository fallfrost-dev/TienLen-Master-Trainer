import {ReviewTurn} from '../types/protocol.ts';
import {maskToCards} from './cards.ts';

export const behaviorKey='tienlen.behavior.v1';
const metrics=['pig_hold_tendency','bomb_trap_tendency','combo_break_rate','early_tempo_aggression','endgame_pair_bias','bluff_pass_rate'] as const;
export type PlayerBehaviorProfile={games_played:number}&Record<typeof metrics[number],number>;

export function loadBehavior():PlayerBehaviorProfile{
  const fresh={games_played:0,pig_hold_tendency:.5,bomb_trap_tendency:.5,combo_break_rate:.5,
    early_tempo_aggression:.5,endgame_pair_bias:.5,bluff_pass_rate:.5};
  try{
    const data=JSON.parse(localStorage.getItem(behaviorKey)??'null');
    if(Number.isSafeInteger(data?.games_played)&&data.games_played>=0 &&
      metrics.every(k=>Number.isFinite(data[k])&&data[k]>=0&&data[k]<=1)){
      fresh.games_played=data.games_played;
      for(const k of metrics)fresh[k]=data[k];
    }
  }catch{ /* storage unavailable */ }
  return fresh;
}

// One observation per game for each metric with an opportunity.
// Neutral priors persist when the deal offered no such decision.
export function updateBehavior(prev:PlayerBehaviorProfile,turns:ReviewTurn[]){
  const next={...prev,games_played:prev.games_played+1};
  const samples=metrics.map(()=>[] as number[]);
  for(const {view,playerMove:m} of turns){
    const hand=maskToCards(view.myHand);
    const played=m.type==='Play'?maskToCards(m.combo.mask):[];
    const remaining=hand.filter(c=>!played.includes(c));
    const choice=view.legalActions.some(a=>a.type==='Play');
    const pair=(cards:number[])=>cards.some((c,i)=>i>0 && (cards[i-1]!>>2)===(c>>2));
    const ranks=Array.from({length:13},(_,i)=>hand.filter(c=>(c>>2)===i).length);
    const bomb=ranks.slice(0,12).some((n,i)=>n===4 || (i<10&&n>=2&&ranks[i+1]!>=2&&ranks[i+2]!>=2));
    if(hand.length>3 && hand.some(c=>c>=48) && view.legalActions.some(a=>a.type==='Play'&&a.combo.highCard>=48))
      samples[0]!.push(Number(!played.some(c=>c>=48)));
    if(view.public.currentTrick && choice){
      if(bomb)samples[1]!.push(Number(m.type==='Pass'));
      if(played.length && pair(hand))samples[2]!.push(Number(played.some(c=>remaining.some(d=>(d>>2)===(c>>2)))));
      if(hand.length>=9)samples[3]!.push(Number(played.some(c=>c>=36)));
      if(view.legalActions.some(a=>a.type==='Pass'))samples[5]!.push(Number(m.type==='Pass'));
    }
    if(remaining.length>=2&&remaining.length<=3&&pair(hand)&&played.length)samples[4]!.push(Number(pair(remaining)));
  }
  metrics.forEach((k,i)=>{
    const s=samples[i]!;
    if(s.length)next[k]=.85*prev[k]+.15*s.reduce((a,b)=>a+b,0)/s.length;
  });
  return next;
}
