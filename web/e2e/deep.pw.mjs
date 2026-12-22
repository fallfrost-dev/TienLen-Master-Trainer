import {test,expect} from '@playwright/test';

test('Deep Arena starts with stored tendencies and requests the 1000 preset',async({page})=>{
  await page.addInitScript(()=>{
    const behavior={games_played:15,pig_hold_tendency:.94,bomb_trap_tendency:.45,
      early_tempo_aggression:.21,combo_break_rate:.1,endgame_pair_bias:.71,bluff_pass_rate:.35};
    localStorage['tienlen.behavior.v1']=JSON.stringify(behavior);
    const send=Worker.prototype.postMessage;
    Worker.prototype.postMessage=function(m,...args){
      if(m.type==='START_ROUND'){
        m.seed=15;
        window.arena=m.arena;
        window.profileMatches=Object.keys(behavior).every(k=>m.behavior?.[k]===behavior[k]);
      }
      if(m.type==='REQUEST_AI_VIEW')window.budget=m.budgetMs;
      return send.call(this,m,...args);
    };
  });
  await page.goto('./');
  await page.locator('.btn--start').waitFor();
  await page.locator('#tab-drills').tap();
  await page.getByText('Deep 1000',{exact:true}).tap();
  await page.locator('[data-actor="1"]').waitFor();
  expect(await page.evaluate(()=>[window.arena,window.profileMatches,window.budget])).toEqual([true,true,1000]);
  await expect(page.locator('.probe-dialog[open]')).toHaveCount(0);
});