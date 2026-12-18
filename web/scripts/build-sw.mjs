import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';

function renderServiceWorkerSource(cacheName, precachePaths) {
  const pathsJson = JSON.stringify(precachePaths, null, 2);
  return `/* Auto-generated offline-first Service Worker for Tiến Lên Master Trainer */
const CACHE_NAME = ${JSON.stringify(cacheName)};
const CACHE_PREFIX = 'tienlen-master-offline-';
const PRECACHE_PATHS = ${pathsJson};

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
`;
}

function walkFiles(dir, baseDir = dir) {
  const out = [];
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...walkFiles(full, baseDir));
    } else if (entry.isFile()) {
      const rel = path.relative(baseDir, full).split(path.sep).join('/');
      if (rel === 'sw.js' || rel === 'precache-manifest.json' || rel.endsWith('.map')) {
        continue;
      }
      out.push(rel);
    }
  }
  return out;
}

export function buildOfflineServiceWorker(rootDir, buildOutDir) {
  const outDir = path.resolve(rootDir, buildOutDir);
  if (!fs.existsSync(outDir)) return;
  const files = walkFiles(outDir).sort();
  const hash = crypto.createHash('sha256');
  for (const rel of files) {
    hash.update(`${rel}:`);
    hash.update(fs.readFileSync(path.join(outDir, rel)));
    hash.update(';');
  }
  const version = hash.digest('hex').slice(0, 12);
  const precachePaths = Array.from(new Set(['', 'index.html', ...files]));
  const swSource = renderServiceWorkerSource(`tienlen-master-offline-${version}`, precachePaths);
  fs.writeFileSync(path.join(outDir, 'sw.js'), swSource, 'utf8');
  fs.writeFileSync(
    path.join(outDir, 'precache-manifest.json'),
    JSON.stringify({ version, precachePaths }, null, 2),
    'utf8',
  );
}
