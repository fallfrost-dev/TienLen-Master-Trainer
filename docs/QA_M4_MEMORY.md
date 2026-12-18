# QA M4 Audit Note — `crates/tienlen-memory` vs `docs/MEMORY_TRAINING_SPEC.md`

**Verdict:** **PASS** — `13 / 13` tests passing (`8/8` in `tests/memory_acceptance.rs` + `5/5` in `tests/qa_memory_audit.rs`), `cargo clippy` clean (`-D warnings`), and `wasm32-unknown-unknown` target check clean.

---

## 1. Audited Requirements & Verification Summary

| Area | Status | Evidence |
| :--- | :---: | :--- |
| **1. Zero-Cheat Live Boundary & `Terminal` Reveal Guard** | **PASS** | `LiveMemoryInput` ingests only `(human_seat, my_hand, &PublicObservation)`. `MemoryEngine::finalize_round` returns `Err(ForensicError::GameNotTerminal)` during both `PublicPhase::Playing` and `PublicPhase::CutWindow`, even if caller passes candidate hands; non-candidate `AiView` during `CutWindow` preserves identical `MemoryLedger` across `DeclineCutWindow`. |
| **2. All 5 Memory Levels (`L1..L5`) & Probe Eligibility** | **PASS** | Exact bitmasks (`TWOS_MASK=4`, `HIGH_TIER_MASK=16`, `JACK_TO_TWO_MASK=20`, `MID_HIGH_MASK=28`, `LOW_TIER_MASK=24`, `FULL_DECK_MASK=52`) and probe boundaries verified (`L3` covers `9/10` unseen counts without touching `3..8` or `OwnerAttribution` on `9..10`; `L5` enforces strictly distinct `event_seq` for `RelativeOrderPair` and exact `TrickSequenceReconstruction` ordering). |
| **3. Scheduler Guardrails & No-Finish Interruption** | **PASS** | `Light`/`Standard`/`Intensive` enforce `min_events_from_start`, `min_cooldown_events`, `max_probes_per_round`, and never fire on `PlayerFinished` or `ToiTrangWon`. |
| **4. No-Assistance Combat HUD Enforcement** | **PASS** | `CombatStandard` and `CombatProBlind` statically reject `show_hud_card_counters`, `show_played_card_log`, `show_live_memory_tracker`, and `ImmediateCorrection`; `CombatProBlind` defaults to `BlankHiddenStack` + `StrictBlind`. |
| **5. 6-Class Error Taxonomy, Latency Scoring & Adaptive Drills** | **PASS** | Verified `SameColorRed` (`♦↔♥`), `SameColorBlack` (`♠↔♣`), `MissedPig` override, `OwnerAttributionError`, `OrderSequenceError`, `PhantomCardRecall` (`FalseUnseen`/`FalsePlayed`/`TimedOutEmpty`), `PassInferenceBlindness`, selective EMA updates, `DrillFocused` non-promotion, `L3->L4` late-phase gating, and deterministic `find_drill_deal` across all 6 archetypes. |

---

## 2. Exact Commands & Observed Results

- `cargo test -p tienlen-memory --release -- --nocapture`: **Exit `0`** (`8/8` `memory_acceptance` + `5/5` `qa_memory_audit`).
- `cargo check -p tienlen-memory --target wasm32-unknown-unknown --release`: **Exit `0`** (`0` warnings).
