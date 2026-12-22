# Gameplay 2.1 handoff

[GitHub Pages](https://fallfrost-dev.github.io/TienLen-Master-Trainer/) runs d20ae60 (cache e7b25d350b19). Source a2edffd and tests 6851c06 follow d1c7ea9. The production WASM SHA-256 matches 2.0. The engine, AI workers and legal move generator did not change.

## Why 2.0 felt fast

TableArena rendered one current combo and useTableMotion faded its predecessor in 205 ms. The old test measured actor and hold changes, with a 1200 ms default and shorter custom intervals possible without motion. Neither the tests nor the trace proved a subsecond default queue race. The prior batch-wide TrickWon check could associate the wrong action with collection or miss an isolated TrickWon after a silent cut window.

## Changes

Each playback frame exposes the public event prefix through that action. Group plays by seat since the last TrickWon. A separate collection frame uses the prefix just before TrickWon, also handling terminal play without that event. Reduced motion clears at the boundary. The final animation completion and a paint opportunity precede the foreground reading clock. Hidden or suspended time does not advance reading. Settings span 500 to 5000 ms. Unversioned 1200 ms values migrate to 2000 because old defaults were persisted automatically. Other custom values survive and pacingVersion 2 preserves an explicit re-selection of 1200. Short portrait screens compact the hand without changing stored preferences.

## Acceptance on Windows

- VERIFIED npm run build in web, Pages built d20ae60, public bundle index-DzgOKPHs.js and 18 cached entries. Chromium offline reload on that origin dealt 13 cards and kept all six played cards with seed 15.
- SIMULATED npm test passed 35 cases. npm run e2e -- --workers=2 passed 20 cases (Chromium and WebKit). In seeded mobile runs, animation state and hit tests for the visible ranks and suits gave 2040–2067 ms Chromium and 2225–2355 ms WebKit before the next turn or unlock. Suspension, probes, reduced motion, Smart Select and safe insets covered. Seed 6 plays 9 then 50 then pass by card ID. Six-card cut, repeated plays, all 12 backs and a clean next trick covered. Chromium recording at 25 fps retained the six cut faces through the subsequent passes. Independent review led to short-screen fixes at 320 x 568.
- SIMULATED node e2e/update.mjs ../../TL21-old with a sibling checkout of gh-pages 6f77a27 upgraded bcc8a00c3d65 to e7b25d350b19. Fixture retained 173 matches, history, level 4, 1800 ms and Smart Select off through IndexedDB recovery.
- SIMULATED seed 15, 390 x 844 DPR 2, headless rAF. Chromium 60 fps. WebKit 49.3 overall, deal 14.3, flight 11.3, hold 59.2. WebKit at the previous 1200 ms dwell averaged 43.9 vs 39.2 previously. Longer holds inflate the default average. Mobile now deals fewer packets and animates the hand as a group. Flight remains a profiling priority.
- NOT TESTED physical iPhone, real lock and resume or OS eviction. The active game remains in memory only.
