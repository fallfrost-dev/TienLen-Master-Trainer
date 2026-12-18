# TienLen-Master-Trainer — Master Architecture & Milestone Development Plan

> **Primary Mandate:** Maximum AI strength (Grandmaster imperfect-information play without LLM APIs or hidden-card cheating) + elite 5-level cognitive memory training.
> **Swarm Mode:** Full Swarm (Coordinator + max 3 concurrent specialized workers across `@research`, `@engine`, `@ai`, `@optimization`, `@memory`, `@ui`, `@qa`).

---

## 1. System Topology & Crate / Package Boundaries

```text
TienLen-Master-Trainer/
├── Cargo.toml                  # Rust workspace (opt-level=3, LTO=thin, zero external crates)
├── docs/
│   ├── RULES_SPEC.md           # Authoritative TLMN rules, bitmasks, zero-sum scoring, AiView boundary
│   ├── MEMORY_TRAINING_SPEC.md # 5 memory levels, stochastic probes, forensic taxonomy, drills
│   ├── UI_DESIGN_SPEC.md       # Obsidian Tactical Table design system + Web Worker architecture
│   └── ARCHITECTURE_AND_PLAN.md# This architecture & milestone blueprint
├── crates/
│   ├── tienlen-core/           # Pure rules engine, CardMask, MoveList, RuleConfig, AiView
│   ├── tienlen-ai/             # HandDecomposer, BeliefModel, SO-ISMCTS, EndgameSolver, 3 Master Styles
│   ├── tienlen-memory/         # MemoryLedger, ProbeScheduler, ForensicAnalyzer, AdaptiveDrillGen
│   ├── tienlen-cli/            # Multi-threaded 100k+ self-play, CEM/SPSA optimizer, Quality Gate suite
│   └── tienlen-wasm/           # Zero-dep C-ABI WASM bridge (session + isolated ai_choose_action)
└── web/                        # Vite + React 19 + TypeScript minimalist dark UI + Web Workers
```

### Strict Dependency & Anti-Cheat Boundaries
1. **`tienlen-ai` CANNOT see hidden opponent hands:** `tienlen-ai` depends solely on `tienlen-core`'s public types (`AiView`, `PublicObservation`, `CardMask`, `Combo`, `Action`, `RuleConfig`). `GameState.hands` and `GameState.rng_seed` are private to `tienlen-core::engine` and never exposed.
2. **`tienlen-memory` CANNOT read hidden opponent hands mid-match:** Ingests solely `(human_seat, my_hand, &PublicObservation)`. Opponent hands are unlocked only post-match (`PublicPhase::Terminal`) for tactical blind-spot commentary.
3. **Browser Web Worker Isolation:** The React UI runs `table.worker.ts` (authoritative `GameSession` + `MemoryEngine`) and `ai.worker.ts` (receives serialized `AiView` ONLY). Bot thinking budget never drops below Master level across Memory Levels `L1..=L5` or Drills.

---

## 2. Core Algorithmic Pipeline (`crates/tienlen-ai`)

1. **Microsecond SWAR + LUT Move Generator (`tienlen-core`)**
   - Stack-allocated `MoveList` (`512` slots × `8B` `PackedMove`, zero heap).
   - **Exact Rank-Cluster Suit Collapse**: Collapses redundant suit choices separated by zero unseen cards (`unseen_mask`), shrinking worst-case 486 combos down to ~28 canonical plays with **zero optimality loss** in tree search and endgame solver.
2. **Exact Separable Hand Decomposition & Boss Detector**
   - Exploits `rank 2` non-participation in Straights/ConsecutivePairs to run a stack-array `[u16; 8192]` subset DP over non-2 cards + exact 2s evaluation in `< 15 µs`.
   - Computes `effective_turns` (Strict Boss combos cost `0.10` turns vs contestable combos `1.00` turn) and runs **`find_guaranteed_win`** (1-player exact forcing proof against `unseen_mask`, `< 2 µs`).
3. **Belief-State Inference & Constrained Determinization**
   - Hard constraints: exact `hand_counts`, first-game `3♠`, 1-card pass ceiling (respecting `forbid_ending_with_2`), and `ToiTrang` non-occurrence invariant.
   - Soft Bayesian log-odds `L[3][52]` + `ComboPassEvents`: voluntary pass urgency updates (never false hard-zeroes on high cards/bombs), lead/straight gap inferences.
   - `O(52)` weighted sequential warm start + `K=32` symmetric Metropolis 2-swap Gibbs sweeps.
4. **Availability-Adjusted PUCT SO-ISMCTS**
   - Shared single-observer info-set tree keyed by public action history (zero silent `CutWindow` side-channel leaks).
   - Selection: `Q_eff(u, a, actor) + c_puct * P_tilde(a | A(u,d)) * sqrt(N_avail(u,a)) / (1 + N(u,a))` with First Play Urgency and incremental zero-sum `DemLa` / `NhatNhiBaBet` normalization.
5. **Hybrid Endgame Exact Solver**
   - Triggered inside root / determinized playouts when `total_remaining <= 14` (or `<= 2` active players with `<= 8` cards each, and deterministic exact when `active_opps == 1` in `NhatNhiBaBet`).
   - Pass 1: Paranoid Alpha-Beta (collusion lower bound); Pass 2: Zero-sum bounded MaxN with 64-bit Zobrist 65,536-entry TT + Boss/Killer/Length move ordering.
6. **Three Distinct Master Styles (`θ ∈ ℝ¹⁶`)**
   - `TempoAssassin` (lead control, fast shedding, aggressive blocking, win+EV blend).
   - `ControlTrap` (2/bomb conservation, baiting & pass-traps, high cut net profit).
   - `PredatorEV` (pure `DemLa` point EV, adaptive endgame urgency, deepest exact solve bias).

---

## 3. Milestone Execution Plan & Swarm Assignments

| Milestone | Scope & Deliverables | Primary Swarm Roles | Verification / Gate |
| :--- | :--- | :--- | :--- |
| **M1: Core Engine & Exact Move Gen** | `crates/tienlen-core`: `CardMask`, `Combo`, `RuleConfig`, `SWAR` `MoveList`, `ToiTrang`, `Chặt Chồng`, `TrickCloseCutWindow`, non-overlapping `Thối` DP, `AiView` boundary. | `@engine` (author)<br>`@qa` (review + tests) | Unit tests for all 10 edge cases, fuzz invariants (`sum(scores)==0`, `S1.ai_view == S2.ai_view`), micro-benchmark (`>2M moves/sec`). |
| **M2: Master AI & Endgame Solver** | `crates/tienlen-ai`: `HandDecomposer`, `find_guaranteed_win`, `BeliefModel` + Gibbs sampler, `SO-ISMCTS` (PUCT-Avail), `EndgameSolver` (Alpha-Beta + MaxN + TT), 3 styles + 5 baselines. | `@ai` (author)<br>`@qa` (anti-cheat & endgame suite) | Deterministic 1-player & 4-player endgame puzzle suite (`100%` exact), anti-cheat hidden-card invariance test, zero-panic rollout fuzz (`10k` random games). |
| **M3: Self-Play Optimization & 100k Quality Gate** | `crates/tienlen-cli`: multi-threaded runner, CEM (40k) + CRN-SPSA (80k) = **>= 120,000 optimization games** + **20,000 held-out verification games** across 4 seat rotations & baselines. | `@optimization` (author & runs)<br>`@qa` (independent verification) | Held-out `95%` bootstrap CI > 0 vs `RuleMaster` & untuned seeds across all seats; distinct behavioral style metrics; `docs/BENCHMARK_REPORT.md`. |
| **M4: 5-Level Memory Engine** | `crates/tienlen-memory`: `MemoryLedger`, `L1..L5` specs, stochastic `ProbeScheduler`, `CombatHudContract`, 6-class `ForensicAnalyzer`, `AdaptiveDrillScheduler`. | `@memory` (author)<br>`@qa` (invariance & taxonomy tests) | Master AI identical across `L1..L5` & drills; all 7 acceptance criteria in `MEMORY_TRAINING_SPEC.md` §8 passing. |
| **M5: WASM Bridge & Minimalist UI** | `crates/tienlen-wasm` (`wasm32-unknown-unknown`) + `web/` (Vite + React + TS + `table.worker` + `ai.worker`): Arena, No-Assistance Combat, `<dialog>` Probes, Forensic Lab, Adaptive Drills. | `@ui` (WASM bridge + frontend)<br>`@qa` (E2E & build check) | `cargo build --target wasm32-unknown-unknown --release`, `npm run build`, Vitest + Playwright/browser interactive smoke check, zero console errors. |
| **M6: Final Quality Gate Audit** | Full regression across `cargo test --release`, anti-cheat audit, endgame suite, 100k+ self-play numbers audit, UI live verification. | `@qa` + Coordinator | Explicit **VERIFIED / NOT TESTED** audit matrix before final delivery. |
