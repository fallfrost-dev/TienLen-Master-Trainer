/* Auto-generated offline-first Service Worker for Tiến Lên Master Trainer */
const CACHE_NAME = "tienlen-master-offline-e7d5c24dc405";
const CACHE_PREFIX = 'tienlen-master-offline-';
const PRECACHE_PATHS = [
  "",
  "index.html",
  "assets/ai.worker-D9BYv4yM.js",
  "assets/index-D_1kVCJD.js",
  "assets/index-DiJ3cVd1.css",
  "assets/lora-latin-wght-normal-BiLcIKcI.woff2",
  "assets/lora-vietnamese-wght-normal-CfJ7gtf3.woff2",
  "assets/manrope-latin-wght-normal-B6Sd7_ZV.woff2",
  "assets/manrope-vietnamese-wght-normal-CYN2vEce.woff2",
  "assets/table.worker-CspTWc-o.js",
  "icons/apple-touch-icon-180.png",
  "icons/icon-192.png",
  "icons/icon-512.png",
  "icons/icon.svg",
  "lora-license.txt",
  "manifest.webmanifest",
  "manrope-license.txt",
  "wasm/tienlen_wasm.wasm"
];

function scopeUrls() {
  const base = self.registration ? self.registration.scope : self.location.href;
  return PRECACHE_PATHS.map((rel) => new URL(rel, base).href);
}

self.addEventListener('install', (event) => {
  event.waitUntil(
    (async () => {
      const cache = await caches.open(CACHE_NAME);
      const urls = scopeUrls();
      await Promise.all(
        urls.map(async (url) => {
          const req = new Request(url, { cache: 'reload' });
          const res = await fetch(req);
          if (!res.ok) {
            throw new Error('Precache failed for ' + url + ' (' + res.status + ')');
          }
          await cache.put(url, res);
        }),
      );
      if (!self.registration || !self.registration.active) {
        await self.skipWaiting();
      }
    })(),
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      const keys = await caches.keys();
      await Promise.all(
        keys
          .filter((key) => key.startsWith(CACHE_PREFIX) && key !== CACHE_NAME)
          .map((key) => caches.delete(key)),
      );
      await self.clients.claim();
    })(),
  );
});

self.addEventListener('message', (event) => {
  if (!event.data || typeof event.data !== 'object') return;
  if (event.data.type === 'SKIP_WAITING') {
    self.skipWaiting();
  }
});

async function networkWithTimeout(request, timeoutMs) {
  const controller = typeof AbortController !== 'undefined' ? new AbortController() : null;
  const timer = controller ? setTimeout(() => controller.abort(), timeoutMs) : null;
  try {
    return await fetch(
      request,
      controller ? { signal: controller.signal } : undefined,
    );
  } finally {
    if (timer !== null) clearTimeout(timer);
  }
}

self.addEventListener('fetch', (event) => {
  const { request } = event;
  if (request.method !== 'GET') return;

  const reqUrl = new URL(request.url);
  if (reqUrl.origin !== self.location.origin) return;

  if (request.mode === 'navigate') {
    event.respondWith(
      (async () => {
        const cache = await caches.open(CACHE_NAME);
        const base = self.registration ? self.registration.scope : self.location.href;
        const indexHref = new URL('index.html', base).href;
        try {
          const fresh = await networkWithTimeout(request, 1500);
          if (fresh && fresh.ok) {
            await Promise.all([
              cache.put(base, fresh.clone()).catch(() => {}),
              cache.put(indexHref, fresh.clone()).catch(() => {}),
            ]);
            return fresh;
          }
        } catch {
          // Offline or slow cellular: fall through cleanly to precached shell
        }
        return (
          (await cache.match(request)) ||
          (await cache.match(indexHref)) ||
          (await caches.match(indexHref)) ||
          Response.error()
        );
      })(),
    );
    return;
  }

  event.respondWith(
    (async () => {
      const cache = await caches.open(CACHE_NAME);
      const cached = (await cache.match(request)) || (await caches.match(request));
      if (cached) {
        return cached;
      }
      const response = await fetch(request);
      if (response && response.ok) {
        cache.put(request, response.clone()).catch(() => {});
      }
      return response;
    })(),
  );
});
