# TienLen-Master-Trainer — Master AI Algorithmic Research Spec

> Produced by `@research` strictly from `docs/RULES_SPEC.md`. Implementation target: `crates/tienlen-ai` (and `SWAR`/`MoveList` primitives in `crates/tienlen-core`).

## 1. Bitmask Move Generation & Lossless Dominance Pruning
- **Worst-Case Combo Bound:** `MAX_MOVES = 512` (exact mathematical ceiling over all 13-card hands is `486` combos at rank-count profile `(3,4,3,3)`).
- **`PackedMove(u64)`:** `bits 0..=51` = `CardMask`, `bits 52..=57` = `high_card (0..=51)`, `bits 58..=60` = `tag` (`0=Single, 1=Pair, 2=Triple, 3=Quad, 4=Straight, 5=ConsecPairs, 6=Pass, 7=DeclineCutWindow`). Stack `MoveList { items: [PackedMove; 512], len: u16 }` = `4,104` bytes, zero heap allocation.
- **SWAR Rank Summaries + LUT:** `present12` and `pair_ranks12` via branchless bitmasks + `PAIR_LUT`/`TRIPLE_LUT` for microsecond combo enumeration.
- **Exact Rank-Cluster Suit Equivalence Theorem:** Partition cards of rank `r < 12` in `my_hand` into unseen-free clusters where no bit of `unseen_mask` separates `a < b`. Keeping only canonical lex-min cluster combinations collapses `(3,4,3,3)` from `486` to `~28` moves with **zero optimality loss** in tree search and exact solver.
- **Rollout-Only Heuristic Pruning:** Single representative per rank signature, reserve bombs on free leads unless `cards_left <= len + 2`, avoid breaking structural melds unless `min_opp_cards <= 3`, prefer minimal winning response (`p = 0.85`).

## 2. Belief-State Inference & Constrained Determinization Sampler
- **Hard Invariants:** Exact `hand_counts`, first-game `3♠`, 1-card pass ceiling (respecting `forbid_ending_with_2`), and `ToiTrang` non-occurrence invariant across `H[o] | played_by[o]`.
- **Soft Bayesian Log-Odds `L[3][52]` + `ComboPassEvents`:** Voluntary pass urgency updates (`1.0 + 2.5 / max(1, sim_counts[leader])`, never false hard-zeroes on high cards or `4-Pairs` cut holds), lead/straight gap deductions, plus exact historical `H_o^(e)` evaluation on `Pair`/`Triple`/`Straight` passes.
- **Symmetric Metropolis 2-Swap Gibbs:** `O(52)` weighted sequential warm start + `K = 24..48` symmetric 2-swaps minimizing hard violations then sampling proportional to `exp(E(H))`.

## 3. Availability-Adjusted PUCT SO-ISMCTS
- **Zero-Leakage Keying:** Keyed purely by `(viewer_hand_mask, canonical_public_state_hash)`. Opponent `CutWindow` decline maps identically to `NoCut` edge so silent checks never leak hidden `4-Pairs`.
- **Selection Formula:**
  `argmax_{a in A(u,d)} [ Q_eff(u, a, actor) + c_puct * P_tilde(a | A(u,d)) * sqrt(N_avail(u,a)) / (1 + N(u,a)) ]`
  with First Play Urgency (`Q_parent - fpu_penalty`) and normalized `P_tilde` over legal moves `A(u,d)`.
- **Zero-Sum Incremental Payoff:** `Delta_r[p] = round_scores[p] - public_scores_delta_root[p]`, scaled by `S_mode = 60.0` (`DemLa`) or `24.0` (`NhatNhiBaBet`) and blended with zero-sum win indicator `lambda_win`.

## 4. Exact Separable Hand Decomposition & 1-Player Forced-Win Solver
- **Separability:** Rank `2` never shares `Straight`/`ConsecutivePairs`; solve `hand & NON_TWOS_MASK` over a `[u16; 8192]` 13-bit subset DP (`< 15 us`) + `hand & TWOS_MASK`. Strict Boss combos cost `0.10` effective turns vs `1.00` for contestable plays.
- **Exact Boss Detection:** Against `unseen_mask` bounded by `max_opp` and `max_active_non_passed`, checking both same-class beats and §4.1 cut bombs (`3-Pairs` cuts `Single(2)` only; `Quad` cuts `Single(2)` & `Pair(2)` & `3-Pairs`; `Triple(2)` uncuttable).
- **`find_guaranteed_win`:** `< 2 us` DFS checking if `my_hand` can shed via a sequence of Strict Boss combos ending in any valid final combo.

## 5. Hybrid Endgame Exact Solver
- Triggered deterministically when `active_opps == 1` (`NhatNhiBaBet`) and inside root / SO-ISMCTS playouts when `total_remaining <= 14` (or `<= 2` active seats with `<= 8` cards each).
- Pass 1: Paranoid Alpha-Beta (proves guaranteed win/positive EV even under 3-way collusion). Pass 2: Zero-Sum Bounded MaxN with 64-bit Zobrist hashing, 65,536-entry TT (`1 MB`), Boss/Killer/Length move ordering, and Exact Rank-Cluster Suit Collapse.

## 6. Three Master Styles (`θ ∈ ℝ¹⁶`) & 120k+ Game Optimization Protocol
- **Styles:** `TempoAssassin` (lead control, fast shedding, win+EV blend), `ControlTrap` (2/bomb conservation, bait/pass-trap, high cut profit), `PredatorEV` (pure DemLa point EV, endgame urgency).
- **Protocol:** CEM warm-start (40k games) + CRN-SPSA fine-tuning (80k games) across 4-seat duplicate rotations & diverse opponent league, followed by 20,000 held-out verification games (`seed % 10 == 9`) requiring `95%` bootstrap CI > 0 vs baselines.
