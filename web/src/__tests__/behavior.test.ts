import {expect,it} from 'vitest';
import {behaviorKey,loadBehavior,updateBehavior} from '../utils/behavior.ts';
import type {ReviewTurn} from '../types/protocol.ts';

it('tracks hoarding once per deal, leaves missing opportunities neutral and loads safe data',()=>{
  localStorage.setItem(behaviorKey,'bad');
  let p=loadBehavior();
  const t={playerMove:{type:'Pass'},view:{myHand:2**48+21,public:{currentTrick:{}},
    legalActions:[{type:'Pass'},{type:'Play',combo:{highCard:48}}]}} as unknown as ReviewTurn;
  for(let i=0;i<15;i++)p=updateBehavior(p,[t,t]);
  expect(p.games_played).toBe(15);
  expect(p.pig_hold_tendency).toBeCloseTo(1-.5*.85**15,6);
  expect(p.bluff_pass_rate).toBe(p.pig_hold_tendency);
  expect(p.bomb_trap_tendency).toBe(.5);
  localStorage.setItem(behaviorKey,JSON.stringify(p));
  expect(loadBehavior()).toEqual(p);
  localStorage.removeItem(behaviorKey);
});