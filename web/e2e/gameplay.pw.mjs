import { test, expect } from '@playwright/test';

// Pin only the deal. Both workers, move generator and Master search run unchanged.
async function open(page, seed) {
  await page.addInitScript(seed => {
    window.seed = seed;
    window.publicPlays = [];
    const listening = new WeakSet();
    const send = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (message, ...args) {
      if (message.type === 'START_ROUND') {
        message.seed = window.seed;
        window.publicPlays = [];
        if(!listening.has(this)){
          listening.add(this);
          this.addEventListener('message',({data})=>{
            if(data.type==='TABLE_SNAPSHOT')window.publicPlays = data.snapshot.public.eventHistory
              .filter(e=>e.type==='ComboPlayed').map(e=>Array.from({length:52},(_,i)=>i)
              .filter(i=>Math.floor(e.combo.mask/2**i)%2));
          });
        }
      }
      return send.call(this, message, ...args);
    };
  }, seed);
  await page.goto('./');
  await page.locator('.btn--start').waitFor({timeout: 15000});
  await page.evaluate(() => {
    window.turns = [];
    window.readable = {};
    // Independently sample the exposed rank and suit of every landed card.
    // Test hit targets as well as animation state, before the next action.
    function sample() {
      const actor = document.querySelector('.center-trick')?.dataset.actor;
      const group = document.querySelector('[data-latest=true]');
      if (actor && group && group.parentElement.dataset.owner === actor) {
        const faces = [...group.querySelectorAll('.playing-card')];
        const readable = faces.length && faces.every(face => {
          const tile = face.parentElement;
          if (tile.getAnimations().some(a => a.playState !== 'finished') ||
              +getComputedStyle(tile).opacity < 1) return false;
          return ['.playing-card__rank', 'svg'].every(selector => {
            const r = face.querySelector(selector).getBoundingClientRect();
            return r.width > 0 && r.height > 0 &&
              face.contains(document.elementFromPoint(r.x+r.width/2, r.y+r.height/2));
          });
        });
        if (readable) window.readable[actor] ??= performance.now();
        else delete window.readable[actor];
      }
      requestAnimationFrame(sample);
    }
    requestAnimationFrame(sample);
    window.phases = [];
    new MutationObserver(() => {
      const stage = document.querySelector('.arena-table-stage');
      const phase = stage?.dataset.phase;
      const actor = document.querySelector('.center-trick')?.dataset.actor;
      const last = window.phases.at(-1);
      if (last?.actor !== actor || last?.phase !== phase) window.phases.push({
        phase, actor, time: performance.now(),
        handY: document.querySelector('.human-hand')?.getBoundingClientRect().top,
      });
    }).observe(document.body, { subtree:true, childList:true, attributes:true, attributeFilter:['data-phase','data-actor'] });
    new MutationObserver(() => {
      const table = document.querySelector('.center-trick');
      const actor = table?.dataset.actor;
      if (window.turns.at(-1)?.actor === actor) return;
      window.turns.push({
        actor, time: performance.now(), text: table.innerText,
        cards: [...table.querySelectorAll('[data-card-id]')].map(c => Number(c.dataset.cardId)),
        locked: document.querySelector('.human-hand').hasAttribute('inert'),
      });
    }).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['data-actor'] });
  });
  await page.locator('.btn--start').tap();
}

test('three consecutive bot plays stay visible before input opens', async ({ page }) => {
  await open(page, 15);
  await page.locator('[data-actor="1"]').waitFor();
  await page.keyboard.press('p');
  await page.locator('.human-hand:not([inert])').waitFor();
  const turns = await page.evaluate(() => window.turns);
  expect(turns.map(t => t.actor)).toEqual(['1','2','3',undefined]);
  const [left,top,right]=await page.evaluate(()=>window.publicPlays);
  expect([left.length,top.length,right.length]).toEqual([2,2,2]);
  expect(turns.slice(0,3).map(t => t.cards)).toEqual([left,[...top,...left],[...top,...left,...right]]);
  const visible = await page.evaluate(() => window.turns.slice(0,3).map((turn,i) =>
    window.turns[i+1].time - window.readable[turn.actor]));
  console.log('All ranks and suits exposed ms', visible);
  expect(Math.min(...visible)).toBeGreaterThanOrEqual(2000);
  const durations = turns.slice(0,3).map((t,i) => turns[i+1].time - t.time);
  console.log('Action intervals ms', durations);
  expect(Math.min(...durations)).toBeGreaterThanOrEqual(2000);
  expect(turns.map(t => t.locked)).toEqual([true,true,true,false]);
  const phases = await page.evaluate(() => window.phases);
  const heights = phases.filter(p => p.actor).map(p => p.handY);
  expect(Math.max(...heights)-Math.min(...heights)).toBeLessThan(1);
  for (const p of phases.filter(p => p.phase === 'hold')) {
    expect(phases[phases.indexOf(p)+1].time - p.time).toBeGreaterThanOrEqual(2000);
  }
  await expect(page.locator('.table-ghost')).toHaveCount(0);
});

test('pause on another tab, show pass, replace an unfinished round', async ({page}) => {
  await open(page, 16);
  await page.locator('[data-actor="1"]').waitFor();
  const tabs = page.getByRole('tab');
  await tabs.nth(1).tap();
  await page.waitForTimeout(1600);
  await tabs.first().tap();
  await expect(page.locator('.center-trick')).toHaveAttribute('data-actor','1');
  await expect(page.locator('.center-trick')).toContainText('An · Bỏ lượt', { timeout: 10000 });
  await page.evaluate(() => { window.seed = 1; });
  await page.locator('[aria-label="Ván mới (Master AI)"]').tap();
  await page.waitForTimeout(1350);
  await expect(page.locator('.human-hand:not([inert]) button')).toHaveCount(13);
  await expect(page.locator('.center-trick')).toContainText('Đánh tự do');
});

test('tap a 3-4-5, cycle, undo, clear, then switch to manual', async ({page}) => {
  await open(page, 1);
  const cards = page.locator('.human-hand button');
  const raised = page.locator('.human-hand [aria-pressed=true]');
  const tap = () => cards.first().tap({position:{x:10,y:30}});
  await tap();
  await expect(raised).toHaveCount(3);
  await expect(page.locator('.selection-readout')).toHaveText('Sảnh 3');
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.getByText('Đổi 1/2').tap();
  await expect(raised).toHaveCount(1);
  await page.getByText('Hoàn tác').tap();
  await expect(raised).toHaveCount(3);
  await page.getByText('Bỏ chọn',{exact:true}).tap();
  await expect(raised).toHaveCount(0);
  await expect(cards).toHaveCount(13);
  await page.locator('[aria-label="Cấu hình"]').tap();
  await page.locator('#cfg-smart').tap();
  await expect(page.locator('#cfg-playback')).toHaveValue('2000');
  await page.locator('#cfg-playback').press('End');
  await expect(page.locator('#cfg-playback')).toHaveValue('5000');
  await page.locator('#cfg-playback').press('Home');
  await expect(page.locator('#cfg-playback')).toHaveValue('500');
  await page.locator('[aria-label="Đóng cấu hình"]').tap();
  await tap();
  await expect(raised).toHaveCount(1);
  await page.locator('.human-controls .btn--primary').tap();
  await expect(page.locator('.center-trick')).toContainText('Bạn · Cóc');
  await expect(cards).toHaveCount(12);
});

test('touch swipe selects a range and one undo restores the hand', async ({page,browserName}) => {

  await open(page, 1);
  const cards = page.locator('.human-hand button');
  // WebKit has no CDP touchMove. Exercise the pointer handlers with touch coordinates.
  await expect(cards.first()).toBeEnabled();
  const session = browserName === 'chromium' ? await page.context().newCDPSession(page) : null;
  for (let i=0;i<5;i++) {
    const box = await cards.nth(i).boundingBox();
    const x = box.x + 12, y = box.y + 34;
    if (session) {
      await session.send('Input.dispatchTouchEvent', {
        type: i ? 'touchMove' : 'touchStart', touchPoints: [{ x, y }],
      });
    } else {
      await cards.first().dispatchEvent(i ? 'pointermove' : 'pointerdown', {
        pointerType: 'touch', pointerId: 1, clientX: x, clientY: y,
      });
    }
    await page.waitForTimeout(45);
  }
  if (session) await session.send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]});
  else await cards.first().dispatchEvent('pointerup', {pointerId: 1, pointerType: 'touch'});
  const raised = page.locator('.human-hand [aria-pressed=true]');
  await expect(raised).toHaveCount(5);
  // Let Chromium finish the fast synthetic fling before the next tap.
  await page.waitForTimeout(400);
  await page.getByText('Hoàn tác').tap();
  await expect(raised).toHaveCount(0);
});

test('Intensive probe follows all actions and releases the human hand after an answer', async ({page}) => {
  test.setTimeout(60000);
  await page.addInitScript(() => {
    // This exact seeded pass sequence belongs to the count-cards rules.
    localStorage.tienlen_master_preferences_v1 = JSON.stringify({
      exactRecall:true,cadence:'Intensive',playbackMs:500,ruleConfig:{gameMode:'DemLa'},
    });
  });
  await open(page, 16);
  const pass = page.locator('.human-controls .btn--secondary');
  for (let i = 0; i < 2; i++) {
    await expect(pass).toBeEnabled({timeout: 12000});
    await pass.tap();
  }
  await page.locator('.probe-dialog[open]').waitFor();
  const turns = await page.evaluate(() => window.turns);
  const actions = turns.filter(t => t.actor !== undefined);
  expect(actions.map(t => t.actor)).toEqual(['1','2','3','0','1','2','3','0','1','2','3']);
  expect(turns.at(-1).time - actions.at(-1).time).toBeGreaterThanOrEqual(500);
  await expect(pass).toBeDisabled();
  const confirm = page.getByText('Xác nhận',{exact:true});
  await expect(page.locator('#probe-modal-title')).toContainText('Xếp lại đúng thứ tự');
  const steps = page.getByRole('group',{name:'Các nước đi trong vòng'}).getByRole('button');
  for (const step of await steps.all()) await step.tap();
  await expect(confirm).toBeEnabled();
  await confirm.tap();
  await expect(page.locator('.probe-dialog[open]')).toHaveCount(0);
  await expect(pass).toBeEnabled();
});

test('instant win publishes and retains the forensic report after navigation', async ({page}) => {
  await open(page, 88);
  await expect(page.getByText(/Chưa đủ dữ liệu để xếp hạng/)).toBeVisible();
  await expect(page.locator('#panel-forensic')).toBeVisible();
  await expect(page.getByTestId('forensic-52-matrix')).toBeVisible();
  await page.waitForFunction(() => localStorage.tienlen_master_match_history_v1);
  expect(await page.evaluate(() => JSON.parse(localStorage.tienlen_master_match_history_v1).length)).toBe(1);
});

test('safe areas and two-row hand stay clear of the controls', async ({page}) => {
  await page.addInitScript(() => {
    localStorage.tienlen_master_preferences_v1 = JSON.stringify({mobileHandLayout:'rows'});
  });
  await open(page, 1);
  await expect(page.locator('.human-hand button').first()).toBeEnabled();
  for (const [width,height,top,bottom,sides] of [[393,852,59,34,0],[375,667,20,0,0],[852,393,0,21,59],[667,375,0,0,0]]) {
    await page.setViewportSize({width, height});
    await page.evaluate(([top,bottom,sides]) => {
      for(const [key,val] of Object.entries({top,bottom,left:sides,right:sides}))
        document.documentElement.style.setProperty('--safe-'+key,val+'px');
    },[top,bottom,sides]);
    await page.waitForTimeout(300);
    const sizes = await page.evaluate(() => {
      const rect = selector => document.querySelector(selector).getBoundingClientRect();
      const cards = [...document.querySelectorAll('.human-hand button')].map(el=>el.getBoundingClientRect());
      return [Math.min(...cards.map(r=>r.left)),Math.max(...cards.map(r=>r.right)),
        rect('.human-controls__actions').bottom,rect('.nav-tablist').top,rect('.app-brand').top,
        Math.min(...cards.map(r=>r.top))-rect('.center-trick__empty').bottom,
        rect('.human-controls__meta').top - Math.max(...cards.map(r=>r.bottom))];
    });
    console.log(width,height,sizes.map(Math.round));
    expect(sizes[0]).toBeGreaterThanOrEqual(sides);
    expect(sizes[1]).toBeLessThanOrEqual(width-sides);
    expect(sizes[2]).toBeLessThanOrEqual(width>height ? height-bottom : sizes[3]);
    expect(sizes[4]).toBeGreaterThanOrEqual(top);
    expect(Math.min(...sizes.slice(5))).toBeGreaterThanOrEqual(-1);
  }
});

test('landing gates observation, suspension cannot consume a turn', async ({page}) => {
  test.setTimeout(45000);
  await open(page, 15);
  const stage = page.locator('.arena-table-stage');
  await expect(stage).toHaveAttribute('data-phase','hold');
  await page.evaluate(()=>window.dispatchEvent(new Event('pagehide')));
  await page.waitForTimeout(2450);
  await expect(page.locator('.center-trick')).toHaveAttribute('data-actor','1');
  const resumed = await page.evaluate(()=>{
    window.dispatchEvent(new Event('pageshow'));
    return performance.now();
  });
  await page.locator('.human-hand:not([inert])').waitFor();
  const log = await page.evaluate(()=>window.phases);
  expect(log.find(p=>p.actor==='2').time-resumed).toBeGreaterThanOrEqual(2000);
  const holds = log.filter(entry=>entry.phase==='hold');
  expect(holds.map(entry=>entry.actor)).toEqual(['1','2','3']);
  for (const entry of holds) {
    const next = log[log.indexOf(entry)+1];
    expect(next.time-entry.time).toBeGreaterThanOrEqual(2000);
  }
});

test('reduced motion skips animation, preserves ordering and mute preference', async ({page}) => {
  await page.emulateMedia({reducedMotion:'reduce'});
  await open(page, 15);
  await page.locator('[data-actor="1"]').waitFor();
  await page.locator('.human-hand:not([inert])').waitFor();
  expect(await page.evaluate(()=>window.phases.some(p=>['deal','enter','collect'].includes(p.phase)))).toBe(false);
  expect(await page.evaluate(()=>window.turns.slice(0,3).map(t=>t.actor))).toEqual(['1','2','3']);
  await page.locator('[aria-label="Cấu hình"]').tap();
  await page.locator('#cfg-volume').press('End');
  for(const id of ['sound','motion','haptics']) await page.locator('#cfg-'+id).tap();
  await page.reload();
  await page.locator('[aria-label="Cấu hình"]').tap();
  await expect(page.locator('#cfg-volume')).toHaveCount(0);
  for(const id of ['sound','motion','haptics']) await expect(page.locator('#cfg-'+id)).not.toBeChecked();
  await page.locator('#cfg-sound').tap();
  await expect(page.locator('#cfg-volume')).toHaveValue('100');
});

test('repeat plays, a six-card cut, passes, flip, then a clean new trick', async ({page}) => {
  test.setTimeout(50000);
  await page.addInitScript(() => {
    localStorage.tienlen_master_preferences_v1 = JSON.stringify({cadence:'Light',playbackMs:500});
  });
  await open(page, 6);
  const pass = page.locator('.human-controls .btn--secondary');
  const waitForInput = async () => {
    await page.waitForFunction(() =>
      document.querySelector('.human-controls .btn--secondary:enabled,.probe-dialog[open]'));
    if (await page.locator('.probe-dialog[open]').count()) {
      await page.locator('.probe-choice').first().tap();
      await page.getByText('Xác nhận',{exact:true}).tap();
    }
    await expect(pass).toBeEnabled();
  };
  for (const id of [9,50]) {
    await waitForInput();
    await page.locator('.human-hand [data-card-id="'+id+'"]').tap({position:{x:9,y:22}});
    await page.locator('.human-controls .btn--primary').tap();
  }
  await waitForInput();
  await expect(page.locator('[data-owner="0"] .trick-group')).toHaveCount(2);
  await expect(page.locator('[data-owner="2"] [data-cut=true][data-latest=true] .playing-card')).toHaveCount(6);
  const ids = await page.locator('.trick-tile').evaluateAll(els=>els.map(e=>e.dataset.tile));
  const played=await page.evaluate(()=>window.publicPlays.flat());
  expect(played.length).toBeGreaterThanOrEqual(11);
  expect(ids.map(Number).sort((a,b)=>a-b)).toEqual(played.sort((a,b)=>a-b));
  for (const [width,height] of [[320,568],[667,375],[393,852]]) {
    await page.setViewportSize({width,height});
    await page.waitForTimeout(180);
    const exposed = await page.locator('.trick-tile .playing-card').evaluateAll(faces =>
      faces.every(face => ['.playing-card__rank','svg'].every(selector => {
        const r = face.querySelector(selector).getBoundingClientRect();
        return r.height >= 9 && face.contains(document.elementFromPoint(r.x+r.width/2, r.y+r.height/2));
      })));
    expect(exposed, 'readable cut at '+width).toBe(true);
  }
  await page.evaluate(count => {
    window.flipped = false;
    function sample() {
      const tiles = [...document.querySelectorAll('.trick-tile')];
      if (tiles.length === count && tiles.every(tile =>
        tile.firstElementChild.getBoundingClientRect().width < 1 &&
        tile.lastElementChild.getBoundingClientRect().width > 12)) window.flipped = true;
      if (!window.flipped) requestAnimationFrame(sample);
    }
    requestAnimationFrame(sample);
  },ids.length);
  await pass.tap();
  await page.locator('[data-phase=collect]').waitFor();
  await page.locator('[data-phase=collect]').waitFor({state:'detached'});
  expect(await page.evaluate(()=>window.flipped)).toBe(true);
  await page.locator('.trick-tile').first().waitFor();
  const fresh = await page.locator('.trick-tile').evaluateAll(els=>els.map(e=>e.dataset.tile));
  expect(fresh.some(id=>ids.includes(id))).toBe(false);
});

test('ranked game continues to third, asks strategic questions and keeps placements after reload', async ({page}) => {
  test.setTimeout(145000);
  await page.emulateMedia({reducedMotion:'reduce'});
  await page.addInitScript(() => {
    localStorage.tienlen_master_preferences_v1 ??= JSON.stringify({playbackMs:500,cadence:'Standard',timerPolicy:{type:'UntimedPractice'}});
  });
  await open(page, 15);
  const result = page.locator('.finish-order');
  const play = page.locator('.human-controls .btn--primary');
  const pass = page.locator('.human-controls .btn--secondary');
  const hand = page.locator('.human-hand:not([inert]) button');
  const probe = page.locator('.probe-dialog[open]');
  const prompts = [];
  for (let i=0;i<55;i++) {
    await page.waitForFunction(()=>document.querySelector(
      '.finish-order,.probe-dialog[open],.human-hand:not([inert]) button,.human-controls .btn--secondary-danger'
    ), null, {timeout:35000});
    if (await result.count()) break;
    if (await probe.count()) {
      const title = await page.locator('#probe-modal-title').innerText();
      prompts.push(title);
      await expect(probe.locator('.probe-eyebrow')).toContainText(/T0[123]/);
      if (/Ai đã về|Hai người nào/.test(title)) {
        expect(await page.locator('.arena-table-stage').getAttribute('data-phase')).toBeNull();
        await expect(probe.locator('.probe-choice')).toHaveCount(4);
        await expect(page.locator('.arena-table-stage .finish-place')).toHaveCount(0);
        await expect(page.locator('.human-hand')).not.toContainText('Bạn về');
      }
      await probe.locator('.probe-choice').first().tap();
      if (title.includes('Hai người nào')) await probe.locator('.probe-choice').nth(1).tap();
      const confirm = page.getByText('Xác nhận',{exact:true});
      if (await confirm.isEnabled()) await confirm.tap();
      await probe.waitFor({state:'hidden',timeout:16000});
    } else if (await page.locator('.human-controls .btn--secondary-danger').count()) {
      await page.locator('.human-controls .btn--secondary-danger').tap();
    } else if (await pass.isEnabled()) {
      await pass.tap();
    } else if(await hand.count()) {
      await hand.first().tap({position:{x:9,y:23}});
      await play.tap({timeout:2500});
    }
    await page.waitForTimeout(120);
  }
  console.log('Prompts',prompts);
  await expect(result.locator('li')).toHaveCount(4);
  const order = await result.locator('strong').allTextContents();
  expect(order.slice().sort()).toEqual(['An','Bạn','Chương','Đan']);
  expect(prompts.length).toBeGreaterThan(0);
  expect(prompts.length).toBeLessThanOrEqual(2);
  expect(prompts.every(t=>/tổng cộng|lá lẻ lớn hơn|đủ 4 lá/.test(t))).toBe(true);
  await page.waitForFunction(()=>localStorage.tienlen_master_match_history_v1);
  const events = await page.evaluate(()=>JSON.parse(localStorage.tienlen_master_match_history_v1)[0].report.eventHistory);
  const shown = await page.evaluate(()=>window.turns.filter(t=>t.actor!==undefined).map(t=>Number(t.actor)));
  expect(shown).toEqual(events.filter(e=>['ComboPlayed','Passed'].includes(e.type)).map(e=>e.player));
  await expect(page.getByText('Độ chính xác ván này')).toBeVisible();
  const finishers = events.filter(e=>e.type==='PlayerFinished').map(e=>['Bạn','Đan','Chương','An'][e.player]);
  expect(finishers).toEqual(order.slice(0,3));
  await page.reload();
  await page.getByRole('tab').nth(1).tap();
  await page.locator('.history-tab').first().tap();
  await expect(result.locator('strong')).toHaveText(order);
});

test('existing count-cards choice survives upgrade and the opening selector saves ranked mode', async ({page}) => {
  await page.addInitScript(() => {
    localStorage.tienlen_master_preferences_v1 ??= JSON.stringify({ruleConfig:{gameMode:'DemLa'}});
  });
  await page.goto('./');
  const mode = page.getByLabel('Thể thức ván mới');
  await expect(mode).toHaveValue('DemLa');
  await mode.selectOption('NhatNhiBaBet');
  await page.waitForFunction(()=>JSON.parse(localStorage.tienlen_master_preferences_v1).ruleConfig.gameMode==='NhatNhiBaBet');
  await page.reload();
  await expect(mode).toHaveValue('NhatNhiBaBet');
});

test('unseen suits require an explicit choice including no cards left', async ({page}) => {
  await page.goto('./');
  await page.locator('[aria-label="Cấu hình"]').tap();
  const exact = page.getByRole('checkbox',{name:'Ghi nhớ chính xác 52 lá'});
  await expect(exact).not.toBeChecked();
  await expect(page.getByText('Đếm bài chiến thuật',{exact:true})).toBeVisible();
  await exact.check();
  await page.getByText('Xem thử',{exact:true}).tap();
  const dialog = page.locator('.probe-dialog[open]');
  const none = dialog.getByText('Không còn lá nào',{exact:true});
  const confirm = dialog.getByText('Xác nhận',{exact:true});
  const spades = dialog.getByRole('button',{name:/Bích/});
  await expect(confirm).toBeDisabled();
  await none.tap();
  await expect(none).toHaveAttribute('aria-pressed','true');
  await spades.tap();
  await expect(none).toHaveAttribute('aria-pressed','false');
  await spades.tap();
  await expect(confirm).toBeDisabled();
  await none.tap();
  await confirm.tap();
  await expect(dialog).toHaveCount(0);
});
