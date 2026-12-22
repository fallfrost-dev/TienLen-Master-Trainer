import {test,expect} from '@playwright/test';

test('Arena to analysis, exact and sampled branches, training',async({page})=>{
  test.setTimeout(170000);
  page.setDefaultTimeout(10000);
  page.on('pageerror',e=>console.error(e.message));
  await page.emulateMedia({reducedMotion:'reduce'});
  await page.addInitScript(()=>{
    localStorage.tienlen_master_preferences_v1=JSON.stringify({playbackMs:500});
    const send=Worker.prototype.postMessage;
    Worker.prototype.postMessage=function(msg,...args){
      if(msg.type==='START_ROUND') msg.seed=15;
      return send.call(this,msg,...args);
    };
  });
  await page.goto('./');
  await page.locator('.btn--start').waitFor();
  await page.locator('#tab-drills').tap();
  await page.locator('.puzzle-options button').first().tap();
  await expect(page.locator('.puzzles [role=status]')).not.toBeEmpty();
  await page.getByText('Master 450',{exact:true}).tap();
  const review=page.getByTestId('review');
  const hand=page.locator('.human-hand:not([inert]) button');
  async function finish(){
    for(let i=0;i<70;i++){
      await page.waitForFunction(()=>document.querySelector(
        '[data-testid=review],.probe-dialog[open],.human-hand:not([inert]) button,.human-controls .btn--secondary-danger'
      ),null,{timeout:40000});
      if(await review.count())return;
      await expect(page.locator('.probe-dialog[open]')).toHaveCount(0);
      const decline=page.locator('.human-controls .btn--secondary-danger');
      const pass=page.locator('.human-controls .btn--secondary');
      if(await decline.count())await decline.tap();
      else if(await pass.isEnabled())await pass.tap();
      else if(await hand.count()){
        await hand.first().tap({position:{x:9,y:23}});
        await page.locator('.human-controls .btn--primary').tap({timeout:3500});
      }
      await page.waitForTimeout(140);
    }
    throw Error('unfinished arena');
  }
  await finish();
  await expect(review).toBeVisible();
  await expect(review).toContainText('ms',{timeout:12000});
  console.log((await review.innerText()).slice(0,190));
  if((await review.innerText()).includes('Sai lầm lớn')){
    await expect.poll(()=>page.evaluate(()=>JSON.parse(localStorage.getItem('tienlen.blunders.v1')??'[]').length)).toBeGreaterThan(0);
  }
  await page.locator('.history-tab').first().tap();
  await page.getByText('Trở về ván vừa chơi',{exact:true}).tap();
  await expect(review).toBeVisible();
  const replay=page.getByText('Đánh lại lượt đã chọn',{exact:true});
  await review.locator('select').selectOption({index:(await review.locator('option').count())-1});
  await replay.tap();
  await review.waitFor({state:'hidden'});
  await finish();
  await expect(review).toContainText('Ván gốc');
  expect(await page.evaluate(()=>JSON.parse(localStorage['tienlen.behavior.v1']).games_played)).toBe(1);
  expect(await page.evaluate(()=>JSON.parse(localStorage.tienlen_master_match_history_v1).length)).toBe(1);
  await review.locator('input').check();
  await replay.tap();
  await expect(hand.first()).toBeVisible();
});
