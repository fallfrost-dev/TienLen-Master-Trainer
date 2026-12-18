# QA M1 Audit Note — `crates/tienlen-core` vs `docs/RULES_SPEC.md`

**Auditor:** `@qa`  
**Date:** 2026-12-17  
**Verdict:** **FAIL (1 Defect Found)** — 19/20 tests pass (`11/11` in `tests/rules_and_engine.rs`, `8/9` in `tests/qa_audit.rs`); 1 adversarial test fails on a confirmed `step` vs `legal_actions` contract mismatch under `forbid_ending_with_2`.

---

## 1. Defect Found

### [DEFECT-M1-01] `forbid_ending_with_2` Free-Lead `Pass` Contract Mismatch (`step` vs `legal_actions`)
- **Locations:**
  - `crates/tienlen-core/src/engine.rs:538-552` (`GameState::step`, `Action::Pass` on free lead)
  - `crates/tienlen-core/src/combo.rs:721-730`, `790-792` (`generate_legal_moves_into`)
  - `crates/tienlen-core/src/engine.rs:922-927` (`legal_moves_into_from_view`)
  - `docs/RULES_SPEC.md:324-331` (§5.3)
- **Description:**
  When `config.forbid_ending_with_2 == true`, on a free lead (`current_trick == None`), if the active player holds **2 to 4 rank-`2` cards and zero non-`2` cards** (e.g. `[2♠, 2♣]`):
  1. `generate_legal_moves_into` / `gs.legal_actions(p)` emits `[Action::Play(Single(2♠)), Action::Play(Single(2♣))]` (because `bit != hand_u64`), so `out.is_empty()` is `false` and **`Action::Pass` is NOT included in `legal_actions`**.
  2. However, `GameState::step(Action::Pass)` at `engine.rs:540` only checks `(self.hands[p.index()].0 & NON_TWOS_MASK) == 0`, which evaluates to `true` for `[2♠, 2♣]`, so **`gs.step(Action::Pass)` returns `Ok(())`** for an action absent from `legal_actions`.
- **Reproducer:** `qa_forbid_2_stuck_on_twos_and_four_pairs_disabled_flag` in `crates/tienlen-core/tests/qa_audit.rs:992` (`left: false, right: true`).
- **Impact:** Violates the core state-machine invariant `a ∈ legal_actions(p) ⇔ step(a).is_ok()` and allows premature Stuck-on-2s `Pass` / resolution while the player still has legal `Single(2)` shedding plays (affecting `NhatNhiBaBet` `Nhì` vs `Bét` ranking by up to 15 points).
- **Recommended Fix (`@engine`):** Align `engine.rs:540` with `combo.rs:790` by requiring `self.hands[p.index()].len() == 1 && (self.hands[p.index()].0 & TWOS_MASK) != 0` (the exact condition under which zero legal card plays exist on a free lead under §5.3.1), and clarify the parenthetical in `docs/RULES_SPEC.md:326-328`.

---

## 2. Audit Checklist Summary

| Area | Status | Notes & Evidence |
| :--- | :---: | :--- |
| **1. Anti-Cheat Isolation (`RULES_SPEC.md` §6)** | **PASS** | `GameState.hands`, `rng_seed`, `cut_declined_mask`, `consecutive_lead_passes`, `cut_window_candidate`, `final_scores` are private (`engine.rs:118-126`), `seed()` is private (`engine.rs:364`). `AiView` / `PublicObservation` leak zero opponent bits. Non-candidate `ai_view` masks `CutWindow` → `Playing` and `current_turn` → `last_player` identically across distinct candidate worlds. `DeclineCutWindow` is silent (`0` events). `reveal_hands_if_terminal()` returns `None` in both `Playing` and `CutWindow`. `from_view_determinization` rejects invalid/tampered hands. *(Note: `GameState::public()`, `phase()`, and `current_turn()` are authoritative driver methods on `GameState`; external AI/memory crates must strictly receive `&AiView` / `&PublicObservation` from `gs.ai_view(viewer)`, never `&GameState`.)* |
| **2. Combos, Suit Ties & Cut Matrix (§3–§4)** | **PASS** | All 6 combo classes, boundaries (`Straight(2)` / `ConsecutivePairs(2)` / rank-`2` straights & pairs rejected; `Straight(3..=12)` & `ConsecutivePairs(3..=6)` accepted), exact suit tie-breakers, forged `Combo` rejection, `3-Pairs` not cutting `Pair(2)`, `Triple(2)` uncuttable, `5-Pairs` / `6-Pairs` matrix, and `2^13` brute-force move-gen oracle (`250` + `100` random hands) verified. |
| **3. `PendingCut`, `CutWindow` & `try_out_of_turn_cut` (§4, §7)** | **PASS** | Chained cut transfer, free-lead / normal-`2` non-cut (`is_cut == false`), `4-Pairs` cutting after passing earlier in the trick and winning immediately (both `try_out_of_turn_cut` and `TrickCloseCutWindow`), bomb-on-bomb `CutWindow` over-cut, `four_pairs_no_turn_needed = false` gating, and `NhatNhiBaBet` finishing-cutter immediate settlement & subsequent immunity verified. |
| **4. `ToiTrang`, `thoi_penalty` DP & Scoring (§5)** | **PASS** | All 7 `ToiTrangKind` tiers + clockwise distance tie-breaker (turn-0 `3♠` & subsequent-game `prev_winner`), `DemLa` 12-vs-13 (`Cóng`), `NhatNhiBaBet` `Cóng on Bét` & `Stuck-on-2s` tie-break verified. `thoi_penalty` matches an independent brute-force disjoint bomb-packing solver across dense overlaps, custom `PenaltyTable`s, and 500 dealt hands. |
| **5. `forbid_ending_with_2` Deadlock Safety (§5.3)** | **FAIL** | Single-`2` free-lead pass & Stuck-on-2s termination work, but `engine.rs:540` diverges from `combo.rs:790` when holding `2..=4` `2`s (see `DEFECT-M1-01`). |

---

## 3. Verification Commands & Observed Results

1. `cargo test -p tienlen-core --test rules_and_engine --release -- --nocapture`  
   - **Result:** Exit `0` — `11 passed; 0 failed` (`0.16s`).  
   - Micro-benchmark: `SWAR MoveList gen (50k x 486 combos): 110.5495ms (2210.99 ns/call)` (`~220M moves/sec`), `100k random 13-card hands: 50.5015ms (505.01 ns/call)`.
2. `cargo test -p tienlen-core --release --no-fail-fast -- --nocapture`  
   - **Result:** Exit `1`  
   - `src/lib.rs` unit tests: `0 passed; 0 failed`  
   - `tests/qa_audit.rs`: `8 passed; 1 failed` (`qa_forbid_2_stuck_on_twos_and_four_pairs_disabled_flag` failed at `qa_audit.rs:992`)  
   - `tests/rules_and_engine.rs`: `11 passed; 0 failed` (`0.14s`)
3. `cargo check --workspace --release`  
   - **Result:** Exit `0` (all 5 workspace crates check cleanly; stub crates report expected `unused_dependencies` warnings only).


---

## 4. Post-Fix Re-Verification Addendum

- **Fix verified:** `crates/tienlen-core/src/engine.rs:539-541` now checks `self.public.config.forbid_ending_with_2 && hand.len() == 1 && (hand.0 & TWOS_MASK) != 0`, matching `generate_legal_moves_into` and `docs/RULES_SPEC.md` §5.3.
- **Re-test Result (`cargo test -p tienlen-core --release`):**
  - `tests/rules_and_engine.rs`: **11 passed; 0 failed**
  - `tests/qa_audit.rs`: **9 passed; 0 failed** (including `qa_forbid_2_stuck_on_twos_and_four_pairs_disabled_flag`)
- **Final M1 Status:** **PASS (20 / 20 tests passing, zero warnings).**
