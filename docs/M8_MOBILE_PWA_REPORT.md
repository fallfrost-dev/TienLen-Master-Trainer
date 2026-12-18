# Milestone 8 Report — iOS Mobile PWA & Cloud Deployment

**Workspace:** `C:\Users\MTC\.gemini\antigravity\scratch\TienLen-Master-Trainer`  
**Target Host Strategy:** GitHub (`fallfrost-dev/TienLen-Master-Trainer`, branch `main` + `gh-pages` live HTTPS deployment) + Vercel Hobby zero-config `vercel.json` (`docs/ci/ci-deploy.yml`, `docs/ci/deploy-vercel.yml`)

---

## 1. Non-Negotiable Constraints Preserved

- **Rust Engine, WASM & Master AI Untouched:** Zero edits to `crates/tienlen-core`, `crates/tienlen-ai`, `crates/tienlen-memory`, or `crates/tienlen-wasm`.
- **Zero AI Nerf on Mobile:** `Master450` (`450 ms`, `AiConfig::master`, `900` ISMCTS iterations, `24` endgame determinizations in `crates/tienlen-wasm/src/lib.rs`) remains the exact default across both desktop and mobile in `web/src/types/protocol.ts` and `web/src/utils/storage.ts`.

---

## 2. Implemented Capabilities

1. **iOS Standalone PWA & Offline Precache (`web/`):**
   - `web/index.html`: `viewport-fit=cover`, `apple-mobile-web-app-capable="yes"`, `apple-mobile-web-app-status-bar-style="black-translucent"`, `theme-color="#0b0e11"`, `manifest.webmanifest`, and opaque `180x180` `apple-touch-icon`.
   - `web/public/manifest.webmanifest` & generated PNG/SVG assets (`web/public/icons/apple-touch-icon-180.png`, `icon-192.png`, `icon-512.png`, `icon.svg`).
   - Build-time precache Service Worker generator (`web/scripts/build-sw.mjs`, wired into `web/vite.config.ts`) emitting `dist/sw.js` and `dist/precache-manifest.json` with a content-SHA256 cache key covering all 12 runtime files (`index.html`, `manifest.webmanifest`, `wasm/tienlen_wasm.wasm`, `assets/ai.worker-*.js`, `assets/table.worker-*.js`, main JS/CSS bundles, and icons) relative to `self.registration.scope`.
   - Lifecycle manager (`web/src/pwa/registerSw.ts`) inspecting `CacheStorage`, SW active/waiting states, online/offline indicator, update action, and dismissible iPhone Safari Add-to-Home-Screen guide (`App.tsx`).

2. **Mobile-First Responsive UI, 13-Card Tray & Touch Swipe (`web/src/styles/global.css`, `TableArena.tsx`, `MemoryProbeModal.tsx`):**
   - **Desktop (`>= 960px`) preserved intact:** top horizontal tab bar, `200px 1fr 200px` 4-seat layout, `64x92` tactile cards, keyboard shortcuts (`Space`, `P`, `Esc`, `S`).
   - **Mobile Portrait (`< 960px`):** compact header + bottom-docked `role="tablist"` respecting `env(safe-area-inset-bottom)`, compact 3-column opponent strip (`Tempo`, `Predator`, `Control`), adaptive **13-card 1-row fan** (`--mobile-fan-overlap` fitting all 13 cards edge-to-edge on `375px–430px`) + **2-row 7+6 grid toggle**, and **touch swipe multi-select gesture** with window-level pointer release cleanup and continuous card-index interpolation.
   - **Mobile Landscape (`max-height: 520px` & landscape):** top header tab integration, compact horizontal top bot strip, horizontal center trick, `env(safe-area-inset-left/right/bottom)` padding, and full action bar visible inside `390px` viewport height.
   - **Thermal & Battery Optimization:** `120ms` probe countdown interval, touch-device blur removal + `batterySaver` mode disabling CSS blur/backdrop filters while retaining `0.98` opaque anti-cheat veil.

3. **Persistent Storage, Match History, Export/Import Backup & Live Benchmark (`web/src/utils/storage.ts`, `ForensicLab.tsx`, `DrillsAndRulesPanel.tsx`, `useEngineBridge.ts`):**
   - Dual IndexedDB (`tienlen_master_trainer_db`) + `localStorage` fallback storing `UserMemoryProfile`, `AppPreferences`, and up to 30 `StoredMatchRecord` entries, plus `navigator.storage.persist()` request and IDB recovery if `localStorage` is purged.
   - Full schema-validated JSON backup Export (download + clipboard copy), Import (file picker + paste), and Reset in `DrillsAndRulesPanel.tsx`.
   - Offline Match History selector in `ForensicLab.tsx`.
   - In-app `Master AI` Web Worker benchmark (`runDeviceBenchmark`) with 52-card-consistent early/mid/endgame test positions.
   - Post-review fix in `useEngineBridge.ts` & `table.worker.ts`: resumes `engineStatus` (`Active`) and bot turn dispatch cleanly after `PROBE_RECORDED` and handles instant *Tới Trắng* terminal deals on `START_ROUND`.

---

## 3. Verification Matrix (Verified vs Pending Real iPhone Hardware Check)

### VERIFIED (Observed Directly via Commands, Tests, & Playwright Chromium)
- **Rust Workspace (`cargo test --workspace --release`):** `40 / 40` passed (`tienlen-core` 20, `tienlen-ai` 6, `tienlen-memory` 13, `tienlen-wasm` 1).
- **Web Build & Unit/Component Tests (`npm run build && npm test`, post-final-edit):** `tsc -b` + `vite build` clean (`1.71s`, 41 modules); Vitest **`5 / 5` files, `25 / 25` tests passed** (`protocol.test.ts` 9, `engineBridge.test.ts` 1, `cards.test.ts` 4, `pwaAndStorage.test.tsx` 4, `components.test.tsx` 7).
- **Direct WASM Benchmark in Node.js V8 (`web/dist/wasm/tienlen_wasm.wasm`):**
  - `150 ms` budget (`350` iters): Early `12.77 ms`, Mid `10.01 ms`, Late `3.95 ms`.
  - `450 ms` Master budget (`900` iters): Early `5.04 ms`, Mid `10.70 ms`, Late `7.29 ms`.
  - `1000 ms` Deep budget (`1800` iters): Early `7.91 ms`, Mid `18.24 ms`, Late `13.77 ms`.
- **Browser Web Worker Live Benchmark (`browser` subagent, `http://127.0.0.1:4173/`, `Master450`):**
  - Mean `25 ms`, Max `59 ms`, Avg Iters `900` (`Early 59ms`, `Mid 10ms`, `Late 6ms`), `0` console errors; Backup JSON `2,075` bytes exported.
- **Playwright Chromium Live PWA & True Offline Audit (`http://127.0.0.1:4173/`):**
  - Service Worker `sw.js` controlled page with `12` cached assets including `/wasm/tienlen_wasm.wasm`, `ai.worker-*`, `table.worker-*`, and `manifest.webmanifest`.
  - Live `Intensive` Memory Probe triggered, submitted, closed, and resumed active gameplay (`probeTriggered: true`, `probeAnswered: true`, `resumedAfterProbe: true`).
  - Mobile Portrait `390x844`: `13` cards fit inside viewport (`minLeft: 22`, `maxRight: 368`), `scrollWidth === 390`, `Tempo`/`Predator`/`Control` untruncated.
  - Mobile Landscape `844x390`: `scrollWidth === 844`, bottom action buttons `actionsBottom: 385 <= 390`.
  - True Offline (`context.setOffline(true)` + page reload): `Offline Active`, `WASM Master · 450ms` ready, started round & dealt `13` cards cleanly offline with `0` console errors.

### PENDING REAL IPHONE DEVICE VERIFICATION (Cannot Execute on Windows Workstation)
- Visual & haptic ergonomics of iPhone Safari **"Add to Home Screen"** standalone launch, Dynamic Island/notch & Home Indicator safe-area margins (`env(safe-area-inset-*)`), Apple Silicon Mobile Safari JIT WASM speed (`Chạy Benchmark (450ms)` on iPhone), iOS `CacheStorage` survival after killing & reopening the standalone PWA in Airplane Mode, and actual finger swipe feel across the 13-card fan.
