// npm run build, then node e2e/update.mjs <previous Pages build directory>
import { chromium, devices, expect } from '@playwright/test';
import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
import { extname, join } from 'node:path';

let root = process.argv[2];
const manifest = () => JSON.parse(readFileSync(join(root, 'precache-manifest.json')));
const previous = manifest().version;
const server = createServer((req, res) => {
  const file = req.url.slice(1) || 'index.html';
  if (![...manifest().precachePaths, 'sw.js'].includes(file)) return res.writeHead(404).end();
  const mime = {'.js':'text/javascript','.html':'text/html','.css':'text/css','.wasm':'application/wasm','.woff2':'font/woff2'};
  res.writeHead(200, {'Content-Type':mime[extname(file)] || 'application/octet-stream','Cache-Control':'no-store'});
  res.end(readFileSync(join(root, file)));
});
const browser = await chromium.launch();
try {
  await new Promise(resolve => server.listen(0,'127.0.0.1',resolve));
  const page = await browser.newPage(devices['iPhone 13']);
  await page.addInitScript(() => {
    const send = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (message, ...args) {
      if (message.type === 'START_ROUND') message.seed = window.offline ? 1 : 88;
      return send.call(this, message, ...args);
    };
  });
  await page.goto('http://127.0.0.1:' + server.address().port);
  await page.waitForFunction(() => !!navigator.serviceWorker.controller);
  await page.locator('.btn--start').tap(); // Six pairs, immediate terminal report
  await page.waitForFunction(() => localStorage.tienlen_master_match_history_v1);
  const history = () => page.evaluate(() => localStorage.tienlen_master_match_history_v1);
  const before = await history();
  expect(JSON.parse(before)).toHaveLength(1);
  const keys = () => page.evaluate(() => caches.keys());
  expect(await keys()).toEqual(['tienlen-master-offline-' + previous]);
  await page.evaluate(async () => {
    const db = await new Promise(resolve => {
      const r = indexedDB.open('tienlen_master_trainer_db');
      r.onsuccess = () => resolve(r.result);
    });
    const state = await new Promise(resolve => {
      const r = db.transaction('kv').objectStore('kv').get('latest_state');
      r.onsuccess = () => resolve(r.result);
    });
    state.profile.totalMatches = 173;
    state.preferences.memoryLevel = 4;
    state.preferences.playbackMs = 1800;
    state.preferences.smartSelect = false;
    const tx = db.transaction('kv','readwrite');
    tx.objectStore('kv').put(state, 'latest_state');
    await new Promise(resolve => { tx.oncomplete = resolve; });
    db.close();
    // Exercise fallback recovery from IDB when the old local mirror is missing.
    localStorage.removeItem('tienlen_master_preferences_v1');
    localStorage.removeItem('tienlen_master_user_memory_profile_v1');
  });
  root = 'dist';
  const current = manifest().version;
  expect(current).not.toBe(previous);
  await page.evaluate(async () => { await (await navigator.serviceWorker.ready).update(); });
  await page.locator('[aria-label="Cấu hình"]').tap();
  await Promise.all([page.waitForEvent('load'), page.getByText('Cập nhật PWA').tap()]);
  await page.waitForFunction(() => localStorage.tienlen_master_user_memory_profile_v1);
  await expect.poll(keys).toEqual(['tienlen-master-offline-' + current]);
  await page.context().setOffline(true);
  await page.reload();
  await page.evaluate(() => { window.offline = true; });
  expect(await history()).toBe(before);
  for (const [seat,name] of [[1,'Đan'],[2,'Chương'],[3,'An']]) {
    await expect(page.locator('[data-seat="'+seat+'"] .seat-name')).toHaveText(name);
  }
  await page.locator('.btn--start').tap();
  await expect(page.locator('.human-hand button')).toHaveCount(13);
  const data = await page.evaluate(() => ({
    matches: JSON.parse(localStorage.tienlen_master_user_memory_profile_v1).totalMatches,
    ...JSON.parse(localStorage.tienlen_master_preferences_v1),
  }));
  expect(data).toMatchObject({matches:173,memoryLevel:4,playbackMs:1800,smartSelect:false,effects:{motion:true,sound:true,volume:35},aiBudget:'Master450'});
  console.log({previous,current,matches:data.matches,offlineDeal:13});
} finally {
  await browser.close();
  server.close();
}
