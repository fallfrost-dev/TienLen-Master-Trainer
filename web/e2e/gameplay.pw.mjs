import { test, expect } from '@playwright/test';

// Pin only the deal. Both workers, move generator and Master search run unchanged.
async function open(page, seed) {
  await page.addInitScript(seed => {
    window.seed = seed;
    const send = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (message, ...args) {
      if (message.type === 'START_ROUND') message.seed = window.seed;
      return send.call(this, message, ...args);
    };
  }, seed);
  await page.goto('./');
  await page.locator('.btn--start').waitFor({timeout: 15000});
  await page.evaluate(() => {
    window.turns = [];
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
  expect(turns.slice(0,3).map(t => t.cards)).toEqual([[0,1],[4,5],[20,21]]);
  const durations = turns.slice(0,3).map((t,i) => turns[i+1].time - t.time);
  console.log('Visible ms', durations);
  expect(Math.min(...durations)).toBeGreaterThanOrEqual(1200);
  expect(turns.map(t => t.locked)).toEqual([true,true,true,false]);
});

test('pause on another tab, show pass, replace an unfinished round', async ({page}) => {
  await open(page, 16);
  await page.locator('[data-actor="1"]').waitFor();
  const tabs = page.getByRole('tab');
  await tabs.nth(1).tap();
  await page.waitForTimeout(1600);
  await tabs.first().tap();
  await expect(page.locator('.center-trick')).toHaveAttribute('data-actor','1');
  await expect(page.locator('.center-trick')).toContainText('Control · Bỏ lượt');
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
  await page.addInitScript(() => {
    localStorage.tienlen_master_preferences_v1 = JSON.stringify({cadence:'Intensive',playbackMs:500});
  });
  await open(page, 16);
  const pass = page.locator('.human-controls .btn--secondary');
  for (let i = 0; i < 2; i++) {
    await expect(pass).toBeEnabled();
    await pass.tap();
  }
  await page.locator('.probe-dialog[open]').waitFor();
  const turns = await page.evaluate(() => window.turns);
  const actions = turns.filter(t => t.actor !== undefined);
  expect(actions.map(t => t.actor)).toEqual(['1','2','3','0','1','2','3','0','1','2','3']);
  expect(turns.at(-1).time - actions.at(-1).time).toBeGreaterThanOrEqual(500);
  await expect(pass).toBeDisabled();
  await page.locator('.probe-choice').first().tap();
  await page.getByText('Xác nhận',{exact:true}).tap();
  await expect(page.locator('.probe-dialog[open]')).toHaveCount(0);
  await expect(pass).toBeEnabled();
});

test('instant win publishes and retains the forensic report after navigation', async ({page}) => {
  await open(page, 88);
  await expect(page.locator('#panel-forensic')).toBeVisible();
  await expect(page.getByTestId('forensic-52-matrix')).toBeVisible();
  await page.waitForFunction(() => localStorage.tienlen_master_match_history_v1);
  expect(await page.evaluate(() => JSON.parse(localStorage.tienlen_master_match_history_v1).length)).toBe(1);
});
