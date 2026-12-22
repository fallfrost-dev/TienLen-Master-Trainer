# Gameplay UX release handoff

[GitHub Pages](https://fallfrost-dev.github.io/TienLen-Master-Trainer/) serves gh-pages commit 83bf711. Cache version 6ef053d4e63d replaces a9b8b6129f4b. The source baseline was 3dca872. The release includes 43c3bf6 (selection), 6b6063a (playback, worker transport, preferences and tests) and 4e1498d (Playwright).

## Implementation

The bridge previously replaced the entire snapshot as soon as each worker returned. React could batch updates, and currentTrick could be unchanged on a pass or cleared at a trick boundary. The bridge now queues new public ComboPlayed and Passed events with their snapshots. The head gets a fresh display interval after React commits and after resuming. Silent cut declines stay private. The AI and table workers exchange the bot view over a MessageChannel. The Master budget, Rust sources and WASM binary are unchanged.

Smart Select starts enabled. A tap with no selection ranks legalActions containing that card. Opening leads prefer longer groups and responses prefer shorter legal plays. The user can cycle choices, edit individual cards, swipe or undo. Only an explicit play submits the engine action. Preferences use the existing v1 schema and storage keys.

## Evidence on Windows

- **VERIFIED** npm run build in web, Pages status built, active production cache with 12 entries, offline refresh and a 13-card deal in Chromium.
- **SIMULATED** npm test passed 33/33. npm run e2e -- --workers=2 passed 12/12 on local production output in Chromium and WebKit with iPhone 13 settings. Chromium used CDP touch input, WebKit used pointer events for the swipe. Both ran real WASM with fixed deals.
- **SIMULATED** PAGES_URL set to the public URL and npm run e2e -- --project=chromium passed 6/6. Seed 15 displayed three bot plays for 1222, 1235 and 1232 ms. Seed 16 covers passing and the Intensive probe. Seed 1 covers 3-4-5. Seed 88 covers terminal navigation.
- **SIMULATED** node e2e/update.mjs <old-build-directory> with gh-pages fd2499c recovered a 173-match test profile and level 4 from IndexedDB after removing the local mirror, retained the stored history and dealt offline.
- **NOT TESTED** Physical iPhone Safari and standalone PWA lock/unlock, OS process eviction and actual finger gestures. Playback is in memory and resumes while the page survives. A hard reload starts a fresh table. Verify these cases on hardware.
