# Milestone 6 Final QA & Release Verification Report

**Workspace:** `C:\Users\MTC\.gemini\antigravity\scratch\TienLen-Master-Trainer`  
**Status:** **Verified (All Build & Automated Test Suites Passing)**

---

## 1. Crate & Frontend Inventory Verified

| Component | Path | Purpose | Size / Binary |
| :--- | :--- | :--- | :--- |
| **Core Rules Engine** | `crates/tienlen-core` | Competitive TLMN rules (`3♠` lead, cut matrix, `Tới Trắng`, `thối` DP, `forbid_ending_with_2`, `AiView` public boundary) | Pure Rust (`#![forbid(unsafe_code)]`, zero deps) |
| **Master AI Engine** | `crates/tienlen-ai` | Hand decomposition DP, Bayesian Gibbs belief model, Availability-PUCT SO-ISMCTS, Zobrist TT Endgame Solver, 5 baselines | Pure Rust (`wasm32` compatible) |
| **Self-Play & Optimizer** | `crates/tienlen-cli` | Multi-threaded duplicate evaluator, CEM + CRN-SPSA optimizer, bootstrap CIs, Quality Gate runner | `tienlen-cli.exe` |
| **Memory Training Engine** | `crates/tienlen-memory` | L1–L5 progressive visibility masks, stochastic probes, No-Assistance Combat HUD, 6-class forensics, adaptive drills | Pure Rust (`wasm32` compatible) |
| **WASM C-ABI Bridge** | `crates/tienlen-wasm` | JSON bridge exposing `tienlen-core` + `tienlen-ai` + `tienlen-memory` to browser Web Workers | `web/public/wasm/tienlen_wasm.wasm` (`373,631` bytes) |
| **Frontend & Workers** | `web/` | Minimalist Obsidian Tactical Table UI (`TableArena`, `MemoryProbeModal`, `ForensicLab`, `DrillsAndRulesPanel`), AI + Table Web Workers | `vite build` (`dist/` in `1.04s`) |

---

## 2. Automated Verification Run (Post-Final-Edit)

Executed after final UI/test polish (`MemoryProbeModal.tsx`, `DrillsAndRulesPanel.tsx`, `components.test.tsx`):

### 2.1 Rust Workspace Tests (`cargo test --workspace --release`) — **40 / 40 Passed**
- `tienlen-core` (`tests/rules_and_engine.rs`): **11 passed; 0 failed**
- `tienlen-core` (`tests/qa_audit.rs`): **9 passed; 0 failed** (details in `docs/QA_M1_CORE.md`)
- `tienlen-ai` (`tests/ai_and_endgame.rs`): **6 passed; 0 failed**
- `tienlen-memory` (`tests/memory_acceptance.rs`): **8 passed; 0 failed**
- `tienlen-memory` (`tests/qa_memory_audit.rs`): **5 passed; 0 failed** (details in `docs/QA_M4_MEMORY.md`)
- `tienlen-wasm` (`tests/wasm_bridge.rs`): **1 passed; 0 failed**

### 2.2 WASM Target Compilation
- `cargo check -p tienlen-core -p tienlen-ai -p tienlen-memory -p tienlen-wasm --target wasm32-unknown-unknown --release`: **Exit `0`** (zero errors)

### 2.3 Post-Param-Bake Quick Self-Play Check (`tienlen-cli.exe --bench-quick`, 16 threads)
- `PredatorEV(64)` vs `[HeuristicDecomp, FlatPimc(6), UntunedIsmcts(48)]`: **400 games in `736 ms` (`543.5 games/s`)**
- Mean EV: **`+6.17`** (95% CI **`[+4.66, +7.77]`**), WinRate: **`38.0%`**, Seats: **`[+7.0, +4.7, +7.4, +5.5]`**

### 2.4 Frontend Production Build & Tests (`web/`) — **20 / 20 Passed**
- `npm run build` (`tsc -b && vite build`): **Exit `0`** (`39 modules transformed`, built in `1.04s`; `dist/assets/index-*.js` `289.49 kB`, `dist/assets/ai.worker-*.js` `3.06 kB`, `dist/assets/table.worker-*.js` `4.19 kB`)
- `npm test` (`vitest run`): **3 test files passed, 20 tests passed, 0 failed**:
  - `src/__tests__/protocol.test.ts`: **9 passed**
  - `src/__tests__/cards.test.ts`: **4 passed**
  - `src/__tests__/components.test.tsx`: **7 passed**

---

## 3. Quality Gate (`docs/BENCHMARK_REPORT.md`)

- **Total Optimization Games:** **127,680** (Stage 1 CEM `14,400` + Stage 2 CRN-SPSA `28,160` per style across `TempoAssassin`, `ControlTrap`, `PredatorEV`)
- **Disjoint Held-Out Verification (`seed % 10 == 9`):** **36,000** games (`163,680` grand total in `738.9s` on 16 threads)
- **Paired Out-of-Sample A/B (3,000 held-out games each):**
  - `TempoAssassin`: `+3.90 -> +4.24` (`+0.34`, 95% CI `[-0.20, +0.85]`, Win `31.9%`)
  - `ControlTrap`: `+3.30 -> +5.45` (`+2.15`, 95% CI `[+1.52, +2.75]`, Win `36.6%`)
  - `PredatorEV`: `+4.23 -> +5.82` (`+1.59`, 95% CI `[+0.99, +2.18]`, Win `35.2%`)
- **Held-Out Multi-Baseline Matchups (`PredatorEV`, 2,000 duplicate games each):**
  - vs `3x RandomBot`: **`+16.09 EV`** (`79.5%` win)
  - vs `3x GreedyLowestBot`: **`+7.17 EV`** (`53.2%` win)
  - vs `3x HeuristicDecomp/RuleMaster`: **`+18.25 EV`** (`53.0%` win)
  - vs `3x FlatPIMC`: **`+2.09 EV`** (`34.6%` win)
  - vs `3x UntunedISMCTS`: **`+2.04 EV`** (`29.4%` win)
  - vs `Mixed Baselines (NhatNhiBaBet)`: **`+1.58 EV`** (`44.0%` win)
- **AI Strength Invariance (L1 vs L5, 100 identical-seed games):** **PASS (`100%` identical AI moves)**

*(Note: The 163,680-game Quality Gate produced the tuned vectors recorded in `docs/BENCHMARK_REPORT.md` prior to baking them directly into `crates/tienlen-ai/src/params.rs`; after baking them in, `--bench-quick` across 400 games and all `40/40` Rust workspace tests were executed and passed.)*
