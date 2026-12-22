# Grandmaster 3.0

Base 129adb1, Pages e62c4e578f2d. Each stage must pass independently before work proceeds.

| Stage | Rust ownership | Web and verification |
| --- | --- | --- |
| 1 | tienlen-memory strategy, probes, forensics and tienlen-wasm JSON | protocol, profile, Settings, MemoryProbeModal, ForensicLab, tactical-gate.mjs |
| 2 | tienlen-ai decomp, belief, ismcts, sim, endgame, params and tienlen-cli runner | ai.worker, native duplicate-seat strength and divergence suites |
| 3 | tienlen-core public event replay, tienlen-ai evaluation, tienlen-wasm table session and terminal export | separate review worker, UI, IndexedDB puzzle store, mobile timeline tests |
| 4 | tienlen-ai belief, search deadlines, transposition tables, WASM build profile | worker time source, local behavior profile, Safari device measurements |

Phase 1 simulation from repository root uses node web/e2e/tactical-gate.mjs. For comparison append --baseline followed by the previous WASM path. Each level uses ranked games with seeds 1 through 80 twice, once taking first legal moves and once choosing seeded random legal moves. Answers are withheld until terminal. Measure majority accuracy separately by binary family. These are not bot-strength tests.

Phase 1 SIMULATED 800 games per build. The baseline scored 549/628 (87.42%) by majority guessing and the new bank 116/207 (56.04%). T05 had 91 negative and 116 positive answers. The L3/L4/L5 basic shares were 18/319, 13/319 and 5/319. T06 fired 67 times, T07 47 and T09 only 3. T06 and T07 sample 100 hands from the pass-aware public belief. No posterior or near-best indexes cross the live wire. Numeric Count carries either a literal or zero-based option. Rating uses the latest 20 tactical audits, independent of legacy profiles. The optional 52-card bank remains available.
