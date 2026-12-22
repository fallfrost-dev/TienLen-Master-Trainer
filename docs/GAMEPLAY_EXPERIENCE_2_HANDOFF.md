# Gameplay Experience 2.0 handoff

[Pages](https://fallfrost-dev.github.io/TienLen-Master-Trainer/) runs gh-pages 6f77a27, cache bcc8a00c3d65. Source commits 49f1d09 (art), c970dae (presentation, motion and audio), 6b05287 (mobile and update tests) follow 8347d58. See GAMEPLAY_UX_HANDOFF.md for the queue and legal selection baseline.

TableArena and useTableMotion measure seats, hand and center pile. The deal uses three packets per seat (one in battery saver). Flight lasts 320 ms with up to two 34 ms offsets. The bridge waits for the final landing before timing observation. Animated plays use at least 1200 ms after landing. Passes and motion-off playback retain the configured interval. Suspension restarts the foreground interval. Stale animation completions cannot advance a new round. Feedback uses gesture-unlocked Web Audio and optional vibration. Fonts ship offline. AI, workers' protocol, rules and WASM are unchanged.

## Windows acceptance

- VERIFIED build in web via npm run build. GitHub Pages reported built for 6f77a27. Chromium loaded the public URL, cached 18 entries, reloaded offline and dealt 13 cards.
- SIMULATED 34 Vitest checks and 18 Playwright cases passed (npm run e2e -- --workers=1, iPhone 13 emulation on Chromium and WebKit). Seeded WASM, simulated visibility and safe insets. Chromium touch via CDP and WebKit synthetic pointer input. Four seeded Chromium checks repeated on Pages passed (three bots, landing and suspension, tap and swipe).
- SIMULATED node e2e/update.mjs ../../TL2-old from web with a sibling checkout of gh-pages 83bf711 upgraded 6ef053d4e63d to bcc8a00c3d65, retained fixture history, settings and 173-match level 4 profile with IndexedDB fallback. Use a fresh checkout of 83bf711 to repeat.
- SIMULATED 10 screen pairs and 20 deal and flight frames captured. Independent visual review prompted Vietnamese font and landscape spacing fixes. Headless requestAnimationFrame samples at 390 x 844 DPR 2, seed 15, yielded 60 fps Chromium (p95 17 ms) and 39.2 WebKit (p95 108 ms). WebKit deal and flight near 11 fps need device profiling.
- NOT TESTED physical iPhone, Dynamic Island, lock and wake, sound quality, vibration, sustained power and memory. Test installed PWA with a retained process and a separate cold launch. Active rounds are in memory only. Force termination loses the unfinished round.
