# Tiến Lên Miền Nam — Memory Training, Probes, Forensics & Adaptive Drills Specification

**Crate target:** `crates/tienlen-memory` (depends solely on `tienlen-core`, `#![forbid(unsafe_code)]`, deterministic, WASM-compatible with host-injected monotonic `u64` millisecond timestamps).
**Companion contract:** [`RULES_SPEC.md`](./RULES_SPEC.md) — reuses `card_id: u8 (0..=51)`, `CardMask`, `Combo`, `ComboKind`, `PlayerId`, `PublicObservation`, `PublicEvent`, and `AiView` verbatim.
**Purpose:** Single engineering source of truth for the 5-level cognitive training engine, zero-cheat stochastic recall probe scheduler, No-Assistance Combat Mode, post-match forensic breakdown, error taxonomy, and adaptive weakness-targeted drill generator.

---

## 1. Architectural Invariants & Zero-Cheat Contracts

### 1.1 Master AI Invariance Guarantee (Non-Negotiable)

Bot playing strength **MUST remain 100% full-strength Master AI** across all 5 Memory Levels (`L1..=L5`), across No-Assistance Combat Mode, and across all Adaptive Drills.

1. **Compile-Time Separation:** `tienlen-ai` accepts **only** `&AiView` (defined in `RULES_SPEC.md` §6.1) and its internal `AiConfig`. `MemoryConfig`, `MemoryLevel`, `ProbePolicy`, and `UserMemoryProfile` live exclusively inside `tienlen-memory` and are **never** passed to `tienlen-ai`.
2. **Zero AI Nerfing:** Search depth, PIMC determinization budget, opponent range belief modeling, cut/trap discipline, and endgame solving inside `tienlen-ai` are bit-for-bit identical whether the human user trains on `Level 1` or `Level 5`.
3. **What Scales Across Levels:** Only the **cognitive tracking scope**, **eligible probe taxonomy**, **probe scoring weights**, and **timing budgets** scale from `L1` to `L5`.

### 1.2 Live Observation-Only Boundary (Anti-Cheat Data Hygiene)

During active play (`PublicPhase::Playing | PublicPhase::CutWindow`), `tienlen-memory` is strictly forbidden from accessing `GameState.hands[other]` or future RNG streams.

```rust
/// Strictly legal observation inputs to the live memory engine during a round.
/// INVARIANT: Contains ZERO private opponent card bits.
pub struct LiveMemoryInput<'a> {
    pub human_seat: PlayerId,       // Typically 0
    pub my_hand: CardMask,          // Only hands[human_seat]
    pub public: &'a PublicObservation,
    pub now_ms: u64,                // Monotonic host clock
}
```

- Every live tracked fact, dead-card inference, pass signal, and probe ground truth is computed **deterministically and exclusively** from `(human_seat, my_hand, &public.event_history, public.played_cards_mask, public.hand_counts)`.
- **Determinization Indistinguishability:** For any two valid game states `S1` and `S2` yielding identical `AiView(human_seat)`, `MemoryEngine::step` and `ProbeScheduler::evaluate` produce **bit-for-bit identical** probe triggers, questions, and ground truths.
- **Post-Match Terminal Unlock (`TerminalReveal`):** Only once `public.phase == PublicPhase::Terminal` may the host pass `[CardMask; 4]` (dealt/remaining hands) into `ForensicAnalyzer::finalize_round` solely to annotate *post-match* tactical blind spots (e.g., confirming whether an opponent who passed on `K♠` held a higher single trap vs was capped).

### 1.3 Zero Pre-Probe Telegraphing & Probe Curtain Isolation

1. **Zero Advance Cues:** Before `ProbeScheduler` emits `ProbeDecision::Trigger(probe)`, no warning flag, audio swell, timer pre-warm, highlight, or animation slowdown may be exposed to the UI or player.
2. **Instant Curtain Isolation:** The frame a probe triggers, the UI MUST lock behind an opaque `ProbeCurtain` **before** rendering the prompt:
   - **Hidden behind curtain:** Center `current_trick` cards, last-played animation/highlight, opponent card stacks, public score deltas, and any table ticker.
   - **Human hand (`my_hand`) visibility:**
     - `HandVisibilityInProbe::RealisticVisible` (Default): `my_hand` remains visible (identical to holding one's cards in a physical match while recalling the discarded pool).
     - `HandVisibilityInProbe::StrictBlind` (Optional Pro/L5 setting): `my_hand` is also veiled behind the curtain during the probe so pure mental table + hand recall is tested.

---

## 2. The 5 Progressive Memory Levels (`MemoryLevel`)

### 2.1 Card Tier Bitmasks (`tienlen-core` Aligned)

Reusing `card_id = rank * 4 + suit` (`rank in 0..=12`, `suit in 0..=3`: `0=♠, 1=♣, 2=♦, 3=♥`):

```rust
pub const TWOS_MASK: u64         = 0x000F_0000_0000_0000; // rank 12 (2): 4 cards
pub const HIGH_TIER_MASK: u64    = 0x000F_FFF0_0000_0000; // ranks 9..=12 (Q,K,A,2): 16 cards
pub const JACK_TO_TWO_MASK: u64  = 0x000F_FFFF_0000_0000; // ranks 8..=12 (J,Q,K,A,2): 20 cards
pub const MID_HIGH_MASK: u64     = 0x000F_FFFF_FF00_0000; // ranks 6..=12 (9..=2): 28 cards
pub const LOW_TIER_MASK: u64     = 0x0000_0000_00FF_FFFF; // ranks 0..=5 (3..=8): 24 cards
pub const FULL_DECK_MASK: u64    = 0x000F_FFFF_FFFF_FFFF; // ranks 0..=12 (3..=2): 52 cards
```

### 2.2 Level Progression Matrix

| Level | Enum Variant | Card Scope | Exact Suit Required? | Owner Attribution Required? | Trick / Turn Order Required? | Core Cognitive Targets & Inference |
| :---: | :--- | :--- | :--- | :--- | :--- | :--- |
| **L1** | `L1PigsAndBombs` | `2`s (`4` cards) + Bombs (`Quad`, `ConsecutivePairs`) seen + `hand_counts[4]` | Yes for `2`s (`♠♣♦♥`) | No (bomb existence & `2` presence/count) | No | Remaining unseen `2`s by suit, unseen `2` count, which bombs/cutters have appeared, opponent remaining card counts. |
| **L2** | `L2HighTier` | `Q, K, A, 2` (`16` cards) + Bombs seen | Yes (`Q..=2`) | **Yes** (`Who played Q♥?`) | No | Full played vs unseen inventory of `Q, K, A, 2` + exact seat attribution + L1 counts/bombs. |
| **L3** | `L3MidHighInference` | `9..=2` (`28` cards) | **Yes** for `J, Q, K, A, 2` (`20` cards); rank-count + blocker suit for `9, 10` (`8` cards) | Yes for `J..=2` + key `Pass` seats | Local pass-context only | Unseen counts across `9..=2`; exact suits for `J..=2`; Straight/Quad/3-Pairs **dead-card inference**; **pass-signal cap tracking**. |
| **L4** | `L4Full52Presence` | All `52` cards (`3..=2`) | **Yes** across all `52` cards | Yes for `J..=2`; **Not required** for `3..=8` | Relative / local only | Exact `played` vs `unseen` presence of every low/mid/high card (`3♠..2♥`) + full-deck straight/bomb elimination + pass signals. |
| **L5** | `L5Grandmaster` | All `52` cards (`3..=2`) | **Yes** (`52/52`) | **Yes** for **all `52` cards** | **Yes — Exact** | Complete 52-card mental replay: exact unplayed cards, WHO played every single card, AND exact trick-by-trick / turn-by-turn chronological play & pass reconstruction. |

### 2.3 `MemoryLevel` & `LevelFocusSpec` Contract

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum MemoryLevel {
    L1PigsAndBombs = 1,
    L2HighTier = 2,
    L3MidHighInference = 3,
    L4Full52Presence = 4,
    L5Grandmaster = 5,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelFocusSpec {
    pub level: MemoryLevel,
    /// Cards whose played/unseen status is actively probed at this level.
    pub presence_mask: CardMask,
    /// Cards requiring exact suit tracking (vs rank-count tracking).
    pub exact_suit_mask: CardMask,
    /// Cards requiring exact player owner attribution when played.
    pub owner_attribution_mask: CardMask,
    /// Enables Combo / Straight / Quad dead-card impossibility probes.
    pub enables_dead_card_inference: bool,
    /// Enables Pass-signal cap & pass-lock probes.
    pub enables_pass_inference: bool,
    /// Enables chronological trick & turn sequence reconstruction.
    pub enables_sequence_reconstruction: bool,
    /// Base probe difficulty multiplier for session score normalization.
    pub difficulty_weight: f32, // L1=1.0, L2=1.25, L3=1.55, L4=1.85, L5=2.25
}
```

---

## 3. Live Memory Ledger (`MemoryLedger`) & Inference Primitives

`MemoryLedger` ingests `PublicObservation::event_history` incrementally by cursor `ingested_event_count: usize`, ensuring `O(1)` amortized cost per turn and zero reliance on hidden state.

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BombRecord {
    pub event_seq: u32,
    pub trick_index: u16,
    pub player: PlayerId,
    pub combo: Combo,       // Quad or ConsecutivePairs(len >= 3)
    pub is_cut: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassObservationRecord {
    pub event_seq: u32,
    pub trick_index: u16,
    pub player: PlayerId,
    /// The active table combo that `player` publicly passed against.
    pub facing_combo: Combo,
    pub facing_player: PlayerId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrickStep {
    Play { event_seq: u32, player: PlayerId, combo: Combo, is_cut: bool },
    Pass { event_seq: u32, player: PlayerId },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrickRecord {
    pub trick_index: u16,
    pub leader: PlayerId,
    pub steps: Vec<TrickStep>,
    pub winner: Option<PlayerId>, // None while trick is still open
}

#[derive(Clone, Debug)]
pub struct MemoryLedger {
    pub human_seat: PlayerId,
    pub my_hand: CardMask,
    pub played_mask: CardMask,
    /// CardMask of cards known by public play to be dead from opponent hands: `my_hand | played_mask`.
    pub known_accounted_mask: CardMask,
    /// Exact unseen mask outside `my_hand` and `played_mask`: `FULL_DECK_MASK & !known_accounted_mask`.
    pub unseen_mask: CardMask,
    /// Who played each card (`None` if unplayed).
    pub card_owner: [Option<PlayerId>; 52],
    /// Event sequence index at which each card was played (`None` if unplayed).
    pub card_played_seq: [Option<u32>; 52],
    pub hand_counts: [u8; 4],
    pub bombs_seen: Vec<BombRecord>,
    pub pass_records: Vec<PassObservationRecord>,
    pub tricks: Vec<TrickRecord>,
    pub ingested_events: usize,
}
```

### 3.1 Deterministic Dead-Card & Boss Inference Helpers

All Level 3–5 inference probes compute ground truth using pure bitmask math on `unseen_mask`:

- **`unseen_rank_count(rank: u8) -> u8`**: `((unseen_mask.0 >> (rank * 4)) & 0b1111).count_ones() as u8`
- **`can_opponents_hold_quad(rank: u8) -> bool`**: `unseen_rank_count(rank) == 4` (if even 1 card of `rank` is in `my_hand` or `played_mask`, **no opponent can hold `Quad(rank)`**).
- **`can_opponents_hold_consecutive_pairs(start_rank: u8, num_pairs: u8) -> bool`**:
  `start_rank + num_pairs <= 12` AND for every `r in start_rank..start_rank + num_pairs`, `unseen_rank_count(r) >= 2` (and `max_opponent_hand_count >= num_pairs * 2`).
- **`can_opponents_hold_straight(start_rank: u8, len: u8) -> bool`**:
  `start_rank + len <= 12` AND for every `r in start_rank..start_rank + len`, `unseen_rank_count(r) >= 1` (and `max_opponent_hand_count >= len`).
- **`highest_unseen_single() -> Option<u8>`**: `if unseen_mask.0 == 0 { None } else { Some((63 - unseen_mask.0.leading_zeros()) as u8) }` — the true current **Boss single** outside the human's hand.

---

## 4. In-Game Random Recall Probes & Stochastic Scheduler

### 4.1 Trigger Windows & Anti-Spam Guardrails

The scheduler evaluates `should_fire_probe(...)` synchronously after each new `PublicEvent` is ingested while `public.phase != PublicPhase::Terminal`.

| Window Kind | Exact Condition on Latest `PublicEvent` | Cognitive Rationale |
| :--- | :--- | :--- |
| `TrickBoundary` | `PublicEvent::TrickWon { .. }` | Tests retention immediately after table cards vanish. |
| `HighImpactPlay` | `ComboPlayed { combo, is_cut, .. }` where `is_cut == true`, `combo.kind` is `Quad \| ConsecutivePairs(_)`, or `(combo.mask.0 & TWOS_MASK) != 0` | Tests tracking immediately after pigs or bombs shift table control. |
| `PassWave` | `Passed { .. }` causing `>= 2` passes in current trick OR passing against a `high_card >= 36` (`>= Q♠`) | Tests working-memory capture of pass caps before the trick closes. |
| `HumanTurnAnchor` | `public.current_turn == human_seat` AND `current_trick.is_some()` AND `tricks.len() >= 2` | Tests real-time recall immediately before a human tactical decision. |

**Mandatory Guardrails:**
- `min_events_from_start`: `4` (never interrupts opening 3 moves).
- `min_events_cooldown`: `7` in `Standard`, `5` in `Intensive` / `Drill`, `9` in `Light`.
- `max_probes_per_round`: `3` in `Standard` (`2` in `Light`, `5` in `Intensive` / `Drill`).
- **Zero-Interruption On Finish:** Never fire a probe on the event that empties the human's or winner's hand (`PublicEvent::PlayerFinished` ending the round or `PublicPhase::Terminal`).

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerWindow {
    TrickBoundary,
    HighImpactPlay,
    PassWave,
    HumanTurnAnchor,
}
```

### 4.2 Memory-Load Weighted Stochastic Hazard Model

To prevent players from predicting probe timing, firing probability is driven by a **Memory-Load Score** `L in [0.0, 1.0]` multiplied by an exposure ramp and sampled via stateless-deterministic `SplitMix64(match_seed ^ PROBE_SALT ^ (event_seq as u64))`:

```text
w_played       = clamp(played_mask.count_ones() as f32 / 44.0, 0.0, 1.0)
w_salience     = 0.35 * has_two_or_bomb_recent + 0.25 * is_trick_boundary + 0.20 * is_pass_wave + 0.20 * recent_high_density
load_score     = clamp(0.45 * w_played + 0.55 * w_salience, 0.05, 1.0)
cooldown_ramp  = clamp((events_since_last_probe - min_cooldown) as f32 / 8.0, 0.25, 1.5)
p_fire         = clamp(base_rate * (0.4 + 1.4 * load_score) * cooldown_ramp, 0.02, 0.72)
```

- `base_rate` defaults: `0.18` (`Light`), `0.28` (`Standard`), `0.42` (`Intensive` / `Drill`).
- Draw `u = (splitmix64(...) >> 11) as f64 * (1.0 / (1u64 << 53) as f64)`. Fire iff `u < p_fire as f64` AND at least one eligible probe exists for the active `MemoryLevel`.

### 4.3 Complete `ProbeKind` Catalog & Level Mapping

Every probe has an unambiguous deterministic ground truth derived solely from `MemoryLedger`, fast structured chip inputs (`ProbeAnswer`), and strict eligibility gates (never asking about `human_seat`'s own played cards on owner probes, never asking empty/trivial questions):

| `ProbeKind` | Min Level | Question Prompt Template | Input UI / `ProbeAnswer` | Ground Truth & Eligibility Gate |
| :--- | :---: | :--- | :--- | :--- |
| `MissingSuitRecall` | **L1** (`2`s)<br>**L2** (`Q..2`)<br>**L3** (`J..2`)<br>**L4–L5** (`3..2`) | `"Which [Rank] suits are STILL UNSEEN (not played & not in your hand)?"` *(or `QueryPolarity::Played`)* | 4-toggle suit mask `[♠,♣,♦,♥]` (`u8`) | Exact 4-bit suit mask in `unseen_mask` (or `played_mask`) for rank `r`. Gate: `r` in level's `exact_suit_mask`, `>= 1` card of rank `r` played so far. |
| `UnseenCountRecall` | **L1** (`2`s / Seat Cards)<br>**L2** (`Q..2`)<br>**L3–L5** (`9..2` / Any) | `"How many [Rank / Tier] remain UNSEEN outside your hand?"` or `"How many cards does [Opponent Seat] currently hold?"` | Numeric pill stepper `0..=13` (`u8`) | `unseen_rank_count(r)` or `hand_counts[seat]`. Gate: target rank has `>= 1` card played, or seat `hand_counts[seat] > 0`. |
| `BombAndCutHistory` | **L1** (kind)<br>**L2–L5** (+ who) | `"Which bomb type(s) have been played so far?"` / `"Who played the [Bomb] in Trick #k?"` | Multi-chip `{None, 3-Pairs, Quad, 4+Pairs}` + optional `PlayerId` | Exact `bombs_seen` set / `bomb.player`. Gate for seat version: `!bombs_seen.is_empty()`. |
| `OwnerAttribution` | **L2** (`Q..2`)<br>**L3–L4** (`J..2`)<br>**L5** (`3..2`) | `"Who played [Card, e.g. Q♥]?"` | Seat selector `[Seat 0..3]` excluding impossible/human when specified | `card_owner[card_id]`. Gate: `card_id` in `level.owner_attribution_mask`, `card_owner[card_id] == Some(p)` with `p != human_seat`. |
| `DeadCardInference` | **L3–L5** | `"Can any opponent still hold Quad [Rank]?"` / `"Can any opponent still hold Straight [9-10-J-Q]?"` / `"Can any opponent hold 3-Pairs on [Start..Start+2]?"` / `"Which single card is currently the highest unseen Boss?"` | Binary `Yes/No` or single `card_id` picker | `can_opponents_hold_quad(r)` / `can_opponents_hold_straight(s, len)` / `can_opponents_hold_consecutive_pairs(s, n)` / `highest_unseen_single()`. Gate: informative (not trivially empty). |
| `PassSignalInference` | **L3–L5** | `"In Trick #k, which opponent(s) passed on [K♠] (signaling cap / pass-lock)?"` / `"Which opponent(s) are currently pass-locked out of normal plays this trick?"` / `"Which seat passed on >= 2 high singles (Q+)?"` | 3-opponent bitmask (`u8`) | Filtered `pass_records` matching `trick_index` & `facing_combo`, or `current_trick.passed_mask`. Gate: `>= 1` matching pass event occurred. |
| `CardPresenceSet` | **L4–L5** | `"Select ALL cards in this 4-card set that have ALREADY BEEN PLAYED (e.g. {5♦, 6♠, 8♥, 9♣})."` | 4-bit subset mask over 4 presented cards (`u8`) | `set_mask & played_mask`. Gate: `>= 1` played and `>= 1` unseen in candidate set (no trivial all-0 / all-1 sets unless random decoy). |
| `RelativeOrderPair` | **L5** | `"Which card was played EARLIER in this round: [Card A] or [Card B]?"` | Choice `[Card A, Card B]` (`u8`) | `card_played_seq[a] < card_played_seq[b]`. Gate: both played by opponents in different `event_seq` (different tricks or non-simultaneous plays). |
| `TrickSequenceReconstruction` | **L5** | `"Reconstruct Trick #k play order (ordered list of plays/passes from leader to winner)."` | Ordered slot builder from Trick #k's candidate `(PlayerId, ComboOrPass)` chips | Exact `tricks[k].steps` sequence. Gate: `tricks[k]` closed with `2..=6` steps. |

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProbeKind {
    MissingSuitRecall,
    UnseenCountRecall,
    BombAndCutHistory,
    OwnerAttribution,
    DeadCardInference,
    PassSignalInference,
    CardPresenceSet,
    RelativeOrderPair,
    TrickSequenceReconstruction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryPolarity { Unseen, Played }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbePayload {
    MissingSuit { rank: u8, polarity: QueryPolarity },
    UnseenRankCount { rank: u8 },
    OpponentCardCount { seat: PlayerId },
    BombHistory { ask_cutter_seat: bool },
    OwnerAttribution { card_id: u8 },
    DeadCardQuad { rank: u8 },
    DeadCardStraight { start_rank: u8, len: u8 },
    DeadCardConsecutivePairs { start_rank: u8, num_pairs: u8 },
    HighestUnseenBoss,
    PassOnCombo { trick_index: u16, facing_combo: Combo },
    CurrentTrickPassLock { trick_index: u16 },
    CardPresenceSet { cards: [u8; 4] },
    RelativeOrderPair { card_a: u8, card_b: u8 },
    TrickSequence { trick_index: u16, candidate_chips: Vec<TrickStep> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbeAnswer {
    SuitMask(u8),                    // 4-bit suit mask (♠=1, ♣=2, ♦=4, ♥=8)
    Count(u8),
    BombMaskAndSeat { bomb_kinds_mask: u8, cutter_seat: Option<PlayerId> },
    Seat(PlayerId),
    SeatMask(u8),                    // 4-bit seat mask (1 << seat)
    Bool(bool),
    CardId(u8),
    SubsetMask(u8),                  // 4-bit mask over presented candidate cards
    EarlierCardChoice(u8),           // 0 = card_a, 1 = card_b
    OrderedTrickSteps(Vec<u8>),      // Indices into candidate_chips
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeInstance {
    pub probe_id: u32,
    pub kind: ProbeKind,
    pub fired_at_event_seq: u32,
    pub last_relevant_event_seq: u32,
    pub played_cards_at_fire: u8,
    pub window: TriggerWindow,
    pub payload: ProbePayload,
    pub expected: ProbeAnswer,
    pub timeout_ms: u32,
}
```

### 4.4 Timer Policy & No-Assistance Probe Lock

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerPolicy {
    /// Timed interrupt: auto-submits current selection on expiration.
    StrictTimed {
        auto_submit_on_expire: bool, // true in Combat / Ranked training
    },
    /// Measures latency silently without auto-failing on expiration.
    UntimedPractice,
}
```

**Default Strict Time Budgets (`timeout_ms`) by Probe Complexity:**
- Simple (`UnseenCountRecall`, `Binary DeadCardInference`, `RelativeOrderPair`, `BombAndCutHistory` kind): **`5_000 ms`** (`4_000 ms` at L5).
- Medium (`MissingSuitRecall`, `OwnerAttribution`, `PassSignalInference`, `CardPresenceSet`): **`7_000 ms`** (`5_500 ms` at L5).
- Complex (`TrickSequenceReconstruction` at L5): **`12_000 ms`**.

**Strict Lock Rules During Active Probe:**
- Game progression (`AiAgent` stepping and human play turn timer) is paused (`EngineStatus::ProbeActive`).
- Undo, card-log drawer, hints, and `DeclineCutWindow` / play inputs are locked until the probe submits or expires.
- Submission is atomic and irreversible (`1` attempt per probe).

---

## 5. No-Assistance Combat Mode ("Thực chiến không trợ giúp")

### 5.1 `AssistanceMode` & `CombatHudContract`

To guarantee authentic competitive transfer ("Thực chiến"), training modes bind an explicit UI & telemetry visibility contract:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssistanceMode {
    /// Full competitive realism: physical card stack visual only, zero numeric helpers.
    CombatStandard,
    /// Hardcore blind mode: uncountable blank opponent card backs, rapid trick clear.
    CombatProBlind,
    /// Drill / guided mode (allows immediate post-probe correction if configured, never HUD counters).
    DrillFocused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpponentCardDisplay {
    /// Fanned card-back visual matching physical card stack thickness; NO numeric badge.
    PhysicalStackOnly,
    /// Single fixed blank card-back icon per active opponent; zero stack-size cue.
    BlankHiddenStack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeFeedbackTiming {
    /// Shows only "Recorded (XXX ms)" mid-match. Grading & truth deferred until Terminal.
    DeferredPostMatch,
    /// Shows immediate truth after probe submission (allowed ONLY in DrillFocused).
    ImmediateCorrection,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombatHudContract {
    pub show_hud_card_counters: bool,         // MUST be false in Combat*
    pub show_played_card_log: bool,           // MUST be false in Combat*
    pub show_live_memory_tracker: bool,       // MUST be false in Combat*
    pub show_count_hint_badges: bool,         // MUST be false in Combat*
    pub show_pass_or_bomb_badges: bool,       // MUST be false in Combat*
    pub opponent_display: OpponentCardDisplay,
    pub trick_clear_delay_ms: Option<u32>,    // None (normal) or Some(1200) in ProBlind
    pub strict_blind_probe_hand: bool,        // false in CombatStandard, configurable true in ProBlind
    pub probe_feedback: ProbeFeedbackTiming,  // MUST be DeferredPostMatch in Combat*
}
```

### 5.2 Mid-Match Zero-Leak Feedback Rule

In `CombatStandard` and `CombatProBlind`, **`probe_feedback` MUST equal `ProbeFeedbackTiming::DeferredPostMatch`**. Showing `"Wrong! 2♥ was played by Seat 2!"` during a live game would refresh the player's working memory and act as an indirect tracking aid. Mid-match, the probe modal displays only `"Ghi nhận (latency ms)"` and returns immediately to the table. All grading, truth diffs, and error tags remain sealed in `SilentTelemetryRecorder` until `PublicPhase::Terminal`.

### 5.3 `SilentTelemetryRecorder`

Records silently throughout the match for post-match forensic generation:
1. Full `MemoryLedger` snapshot per `event_seq` (plays, passes, cuts, tricks).
2. Human turn decision latencies (`turn_ready_ms` -> `action_commit_ms`).
3. All `ProbeAuditRecord`s (prompt snapshot, candidate context, user answer, ground truth, `response_latency_ms`, `timed_out`, `last_relevant_event_seq` for lag calculation).

---

## 6. Post-Match Forensic Analysis & Error Taxonomy

### 6.1 Exact 6-Class Error Taxonomy (`MemoryErrorKind`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MemoryErrorKind {
    /// Quên Heo: any recall failure involving rank 12 (2♠, 2♣, 2♦, 2♥).
    MissedPig = 0,
    /// Nhầm chất: right rank awareness, swapped ♦/♥ (red) or ♠/♣ (black), or wrong suit within rank.
    SuitConfusion = 1,
    /// Nhớ đúng lá nhưng nhầm người đánh: correct card played status, wrong PlayerId.
    OwnerAttributionError = 2,
    /// Nhớ nhầm thứ tự trước/sau: inverted chronological order of plays/passes/tricks.
    OrderSequenceError = 3,
    /// Tưởng lá đã ra vẫn còn hoặc ngược lại: presence hallucination (FalseUnseen / FalsePlayed / Timeout).
    PhantomCardRecall = 4,
    /// Bỏ qua tín hiệu Pass: missed who passed on a key combo, pass-lock status, or pass-cap signal.
    PassInferenceBlindness = 5,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuitConfusionDetail {
    SameColorRed,   // Swapped ♦ <-> ♥
    SameColorBlack, // Swapped ♠ <-> ♣
    CrossColor,     // Swapped {♠,♣} <-> {♦,♥}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhantomDetail {
    FalseUnseen,    // Recalled an already-played card as still unseen
    FalsePlayed,    // Recalled an unseen card as already played
    TimedOutEmpty,  // Timer expired with no response submitted
}
```

### 6.2 Deterministic Error Classification Rules (`classify_probe_error`)

When a probe does not achieve exact match (`accuracy_ratio < 1.0`), `classify_probe_error` outputs `{ primary_error: MemoryErrorKind, secondary_errors: Vec<MemoryErrorKind>, suit_detail, phantom_detail }`:

1. **Expired with empty selection (`timed_out && is_empty`):**
   - `primary = PhantomCardRecall (TimedOutEmpty)`; if probe target rank is `2`, add `secondary = MissedPig`.
2. **`PassSignalInference`:**
   - `primary = PassInferenceBlindness`.
3. **`TrickSequenceReconstruction` / `RelativeOrderPair`:**
   - If the set of `(player, combo_or_pass)` matches the true items (`multiset_equal`) and only position/order differs (`kendall_inversions > 0`) -> `primary = OrderSequenceError`.
   - If card/combo identities match but at least one `player` is swapped -> `primary = OwnerAttributionError` (plus `OrderSequenceError` if order also wrong).
   - If cards outside the trick were injected or trick cards omitted -> `primary = PhantomCardRecall` (plus `OrderSequenceError` / `MissedPig` as secondary if applicable).
4. **`OwnerAttribution`:**
   - Wrong `PlayerId` -> `primary = OwnerAttributionError`. If target `card_id >= 48` (`rank == 12`, a `2`), promote `primary = MissedPig` and record `secondary = OwnerAttributionError` (so both `MissedPig` and seat-attribution blind spots update in `UserMemoryProfile`).
5. **`MissingSuitRecall` / `CardPresenceSet`:**
   - Evaluate per rank `r` present in the probe:
     - Let `exp = expected_suit_mask(r)`, `ans = answered_suit_mask(r)`, `missing = exp & !ans`, `extra = ans & !exp`.
     - If `exp.count_ones() == ans.count_ones()` and `exp != ans`: **Pure `SuitConfusion`**! Tag `SameColorRed` if `(missing | extra) & 0b1100 == (missing | extra)` (`♦/♥`), `SameColorBlack` if `(missing | extra) & 0b0011 == (missing | extra)` (`♠/♣`), else `CrossColor`.
     - If `missing != 0 && extra != 0` (different counts): `SuitConfusion` + `PhantomCardRecall`.
     - If `missing != 0 && extra == 0` or `missing == 0 && extra != 0`: `PhantomCardRecall` (`FalseUnseen` if played cards missed / unseen claimed, `FalsePlayed` if vice versa).
   - **Pig Priority Override:** Whenever `r == 12` (`2`) fails, `primary = MissedPig` and any `SuitConfusion` / `PhantomCardRecall` becomes `secondary`.
6. **`UnseenCountRecall` / `DeadCardInference` / `BombAndCutHistory`:**
   - Target is rank `2` -> `primary = MissedPig` (`secondary = PhantomCardRecall`).
   - Wrong cutter seat in `BombAndCutHistory` -> `primary = OwnerAttributionError`.
   - Any other count/existence/boss mismatch -> `primary = PhantomCardRecall` (`FalseUnseen` if over-estimated unseen count, `FalsePlayed` if under-estimated unseen count).

### 6.3 Latency-Weighted Accuracy Score

Every probe computes partial-or-exact `accuracy_ratio in [0.0, 1.0]`:
- Single-choice probes (`OwnerAttribution`, `Binary DeadCard`, `RelativeOrderPair`, `UnseenCountRecall` exact): `1.0` if exact match, `0.0` otherwise (for `UnseenCountRecall` in `L1..L2`, optional strict `0.0` on off-by-1 so memory grading stays crisp).
- Multi-bit set probes (`MissingSuitRecall`, `CardPresenceSet`, `PassSignalInference` mask): Jaccard accuracy `|E ∩ A| as f32 / |E ∪ A| as f32` (or `1.0` if both empty).
- Sequence probes (`TrickSequenceReconstruction`): `0.5 * jaccard_items + 0.5 * (1.0 - normalized_kendall_distance)`.

**Latency Decay Multiplier (`speed_factor`):**
Let `T_fast = timeout_ms * 0.30` (e.g., `1_500 ms` on a `5_000 ms` budget) and `T_max = timeout_ms`:

```text
if timed_out_empty || accuracy_ratio == 0.0:
    speed_factor = 0.0
else if mode == UntimedPractice || response_latency_ms <= T_fast:
    speed_factor = 1.0
else:
    ratio = clamp((response_latency_ms - T_fast) as f32 / (T_max - T_fast) as f32, 0.0, 1.0)
    speed_factor = 1.0 - 0.15 * ratio   // Smoothly decays from 1.00 down to 0.85 at deadline

probe_weighted_score = accuracy_ratio * speed_factor
```

**Match Memory Score (`0.0 ..= 100.0`):**
`session_memory_score = 100.0 * mean(probe_weighted_score across match probes)`
Round to one decimal before grading. No probes means Unrated and no mastery update.
Grades: `S+ (>= 98)`, `S (92..98)`, `A (85..92)`, `B (70..82)`, `C (55..70)`, `D (< 55)`.

### 6.4 Retention Decay Across Game Duration & Exposure Lag

Each `ProbeAuditRecord` is tagged along **two orthogonal temporal axes**:

1. **Round Phase Bucket (Interference Load across Match Duration):**
   - `PhaseBucket::Early`: `played_mask.count_ones() <= 14` (Tricks ~1–3)
   - `PhaseBucket::Mid`: `15 <= played_mask.count_ones() <= 29` (Peak collision & straight/pass traffic)
   - `PhaseBucket::Late`: `played_mask.count_ones() >= 30` (Endgame push & accumulation)
   - **Retention Decay Slope (`decay_index`):** `avg_weighted_score[Late] - avg_weighted_score[Early]` (negative value quantifies late-game working-memory collapse).

2. **Exposure-to-Probe Lag (`LagBucket` — Encoding vs. Decay Diagnostic):**
   - `lag_events = probe_event_seq - last_relevant_event_seq` (e.g. events since `Q♥` was played, or since the latest `2` / pass occurred):
     - `ShortLag (1..=5 events)`: Failure here indicates an **Encoding / Attention Failure** (player didn't register the card even moments after seeing it).
     - `MediumLag (6..=14 events)`: Failure indicates **Interference Sensitivity**.
     - `LongLag (15+ events)`: Failure indicates **Long-Horizon Retention Decay**.

### 6.5 `MatchForensicReport` Schema

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseBucket { Early = 0, Mid = 1, Late = 2 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LagBucket { Short = 0, Medium = 1, Long = 2 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForensicGrade { S, A, B, C, D }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhaseStats {
    pub probe_count: u16,
    pub raw_accuracy_pct: f32,
    pub weighted_score: f32,
    pub median_latency_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProbeAuditRecord {
    pub probe: ProbeInstance,
    pub user_answer: Option<ProbeAnswer>,
    pub timed_out: bool,
    pub response_latency_ms: u64,
    pub accuracy_ratio: f32,
    pub weighted_score: f32,
    pub phase_bucket: PhaseBucket,
    pub lag_bucket: LagBucket,
    pub primary_error: Option<MemoryErrorKind>,
    pub secondary_errors: Vec<MemoryErrorKind>,
    pub suit_detail: Option<SuitConfusionDetail>,
    pub phantom_detail: Option<PhantomDetail>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TacticalBlindnessNote {
    pub event_seq: u32,
    pub trick_index: u16,
    pub related_error: MemoryErrorKind,
    pub summary: String, // e.g. "Seat 2 passed K♠ (capped at Q), yet 2♠ was spent unnecessarily."
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchForensicReport {
    pub match_seed: u64,
    pub level: MemoryLevel,
    pub assistance_mode: AssistanceMode,
    pub raw_accuracy_pct: f32,
    pub latency_weighted_score: f32,
    pub median_latency_ms: u64,
    pub grade: ForensicGrade,                     // S, A, B, C, D
    pub error_counts: [u16; 6],                   // Indexed by MemoryErrorKind
    pub suit_confusion_breakdown: [u16; 3],       // [SameColorRed, SameColorBlack, CrossColor]
    pub seat_confusion_matrix: [[u16; 4]; 4],     // [true_rel_seat][answered_rel_seat]
    pub phase_scores: [Option<PhaseStats>; 3],    // Early, Mid, Late
    pub retention_decay_index: Option<f32>,       // Late - Early
    pub lag_accuracy: [Option<f32>; 3],           // Short, Medium, Long lag
    pub probe_audits: Vec<ProbeAuditRecord>,
    /// Populated ONLY after PublicPhase::Terminal with revealed hands [CardMask; 4].
    pub full_deal_hands: Option<[CardMask; 4]>,
    pub tactical_blindness_notes: Vec<TacticalBlindnessNote>,
}
```

---

## 7. Adaptive Weakness-Targeted Drill Generator

### 7.1 Rolling `UserMemoryProfile`

Updated atomically after every round/drill using Exponential Moving Average (`alpha = 0.25`, clamped to `[0.0, 1.0]`) so recent mastery cleanly supersedes old mistakes:

```rust
pub struct UserMemoryProfile {
    pub total_matches: u32,
    pub total_probes: u32,
    /// EMA error rate [0.0..=1.0] for each of the 6 MemoryErrorKind categories.
    pub error_ema: [f32; 6],
    /// EMA error rate by rank tier: [Low(3..8), Mid(9..10), High(J..A), Pig(2)].
    pub rank_tier_error_ema: [f32; 4],
    /// EMA error rate by suit confusion type: [Red(♦/♥), Black(♠/♣), CrossColor].
    pub suit_error_ema: [f32; 3],
    /// EMA error rate by relative opponent seat: (owner + 4 - human_seat) & 3 (indices 1,2,3).
    pub relative_seat_error_ema: [f32; 4],
    /// EMA error rate across round duration: [Early, Mid, Late].
    pub phase_error_ema: [f32; 3],
    /// Per-level rolling stats for promotion gating.
    pub level_mastery: [LevelMasteryStats; 5],
}
```

**EMA Update Rule per Probe Audit:**
- For each error class `k`: target `y_k = 1.0` if `k` is primary error, `0.5` if `k` is secondary error, `0.0` if probe was correct (and `k` was tested by that probe!). Only probes capable of triggering `k` update `error_ema[k]` — ensuring e.g. L1 matches don't artificially drive `PassInferenceBlindness` to `0.0`!
- `ema_new = (1.0 - alpha) * ema_old + alpha * y`.

### 7.2 Deterministic Drill Scenario Generator (`DrillArchetype`)

At turn 0 (before play starts), `AdaptiveDrillScheduler` inspects `UserMemoryProfile` and selects the highest-priority `DrillArchetype` (using `arg_max(error_ema)` with a `15%` deterministic UCB/rotation floor so drills don't stagnate):

| Worst Weakness (`MemoryErrorKind`) | Selected `DrillArchetype` | Deterministic Deal Filter (`CardMask` Predicate at Turn 0, **no `ToiTrang`**) | Bot AI Strength |
| :--- | :--- | :--- | :---: |
| `MissedPig` | `PigWarfare` | All four `2`s split across `>= 3` seats; human holds `<= 1` two; `>= 1` Bomb (`Quad` or `3-Pairs`) exists across opponent hands. Maximizes `2`-overplay and cut tensions. | **100% Master AI** |
| `SuitConfusion` | `SuitMirrorClash` | At least `3` ranks in `9..=2` have red pairs `(♦, ♥)` or black pairs `(♠, ♣)` split across **separate opponent hands** (biased by `suit_error_ema` Red vs Black). | **100% Master AI** |
| `OwnerAttributionError` | `OwnerCrossfire` | High cards (`J..=2`) distributed relatively evenly (`>= 3` per opponent), with at least `4` high cards placed in the user's worst-tracked `relative_seat` (`arg_max(relative_seat_error_ema[1..=3])`). | **100% Master AI** |
| `PhantomCardRecall` | `MidRankStraightStorm` | High mid-rank density (`7..=A` spread across all 4 seats so `>= 3` seats hold straight potential and split ranks), minimal Quads, forcing rapid dead-card subtraction. | **100% Master AI** |
| `PassInferenceBlindness` | `PassTrapDiscipline` | Asymmetric control deal: at least one opponent holds a strong lead control cluster (`>= 2` high cards `A/2` + short runs) while another holds disconnected middle singles (`10/J/Q` without `A/2`), producing frequent natural Master-AI pass waves. | **100% Master AI** |
| `OrderSequenceError` *(or `Late` decay)* | `EnduranceSequence` | Balanced low-bomb, low-`2`-clustering deal promoting long multi-trick rounds (`8+` tricks), paired with `Intensive` probe cadence weighted toward `Late` phase and `RelativeOrderPair` / `TrickSequenceReconstruction`. | **100% Master AI** |

**Bounded Deterministic Deal Search (`find_drill_deal`):**
1. Start from `base_seed: u64`, iterate `attempt in 0..4096`:
2. Compute `candidate_seed = splitmix64(base_seed ^ ((attempt as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)))`.
3. Shuffle `[0..52]` via `tienlen-core` deterministic Fisher-Yates, check `!has_any_toi_trang(hands)`, and evaluate `archetype_fitness_score(hands, archetype) in 0..=100`.
4. Return the first seed achieving `fitness >= threshold` (typically found in `< 50` attempts, `< 0.1 ms`), or fall back to the highest-scoring candidate across `4096` attempts. Guarantee: **O(1) bounded startup, 100% deterministic replay from `(base_seed, archetype)`**.
5. Once the deal starts, `tienlen-memory` hands `GameState` to `tienlen-core` and runs **100% unmodified `tienlen-ai` Master bots**.

### 7.3 Adaptive Probe Weighting (`compute_probe_weights`)

Within any match or drill, the scheduler weights eligible `ProbeKind`s and internal target entities directly from `UserMemoryProfile`:

```text
weight(probe_kind) = base_level_weight(level, probe_kind)
                   * clamp(1.0 + 3.0 * profile.error_ema[primary_error_of(probe_kind)], 1.0, 4.0)
```

- **Entity-Level Targeting Inside a Probe:**
  - `OwnerAttribution`: When multiple opponent-played cards are eligible, sample with probability proportional to `1.0 + 2.5 * profile.relative_seat_error_ema[rel_seat(card_owner)]`.
  - `MissingSuitRecall`: Bias rank selection toward `Pig` (`rank 12`) if `error_ema[MissedPig]` is elevated, or ranks with split red/black suits if `suit_error_ema[Red | Black]` dominates.
  - **Temporal Phase Bias:** If `phase_error_ema[Late] > phase_error_ema[Early] + 0.15`, boost `w_played` in `p_fire` so more probes fire in `Mid`/`Late` windows to build interference stamina.

### 7.4 Level Progression & Remedial Recommendation Gates

| Transition | Mandatory Eligibility Gate (Combat Mode Only) |
| :--- | :--- |
| **`L1 -> L2`** | `>= 5` Combat rounds & `>= 12` probes at L1; rolling `latency_weighted_score >= 82%`; `error_ema[MissedPig] <= 0.12`. |
| **`L2 -> L3`** | `>= 6` Combat rounds & `>= 16` probes at L2; rolling score `>= 82%`; `error_ema[OwnerAttributionError] <= 0.18`. |
| **`L3 -> L4`** | `>= 8` Combat rounds & `>= 22` probes at L3; rolling score `>= 80%`; `error_ema[PassInferenceBlindness] <= 0.20` and `Late` score `>= 70%`. |
| **`L4 -> L5`** | `>= 10` Combat rounds & `>= 28` probes at L4; rolling score `>= 82%`; `error_ema[PhantomCardRecall] <= 0.15`. |
| **Remedial Drill Trigger** | Automatic recommendation (never forced lock) if `3` consecutive Combat rounds score `< 60%` OR any `error_ema[k] >= 0.40`. |

---

## 8. Explicit Verification & Acceptance Test Matrix

All implementations in `crates/tienlen-memory` MUST satisfy the following deterministic test suite:

| # | Test Invariant | Verification Criteria |
| :-: | :--- | :--- |
| **1** | **Zero-Cheat Live Boundary** | Construct two `GameState`s `S1`, `S2` with identical `hands[0]`, `hand_counts`, and `event_history`, but swapped hidden opponent cards (`hands[1..3]`). Assert `MemoryEngine::step` and `ProbeScheduler` produce bit-for-bit identical ledgers, trigger decisions, prompts, and ground truths. |
| **2** | **Master AI Level Invariance** | Run identical game seeds under `L1`, `L3`, `L5`, and `PigWarfare` drill; assert AI moves (`tienlen-ai::choose_action`) are 100% identical given equal `AiView`s across all levels. |
| **3** | **All 5 Levels Eligibility Filtering** | Assert `L1` never emits `OwnerAttribution` or `TrickSequenceReconstruction`; `L2` never emits `DeadCardInference` on `9..10` or `CardPresenceSet` on `3..8`; `L4` never emits `OwnerAttribution` on `3..8`; `L5` covers full 52-card owners + sequence reconstruction. |
| **4** | **No-Assistance Combat Enforcement** | Assert `AssistanceMode::CombatStandard` and `CombatProBlind` statically reject `show_hud_card_counters = true`, `show_played_card_log = true`, or `ProbeFeedbackTiming::ImmediateCorrection`. |
| **5** | **Exact 6-Class Error Taxonomy** | Unit tests triggering each of `MissedPig`, `SuitConfusion` (`SameColorRed` `♦↔♥`, `SameColorBlack` `♠↔♣`), `OwnerAttributionError`, `OrderSequenceError`, `PhantomCardRecall` (`FalseUnseen`, `FalsePlayed`, `TimedOutEmpty`), and `PassInferenceBlindness` verify deterministic classification. |
| **6** | **Latency Scoring & Retention Decay** | Assert `t <= T_fast` -> `1.0x`, `t == T_max` -> `0.5x`, `timed_out_empty` -> `0.0x`, and `Early/Mid/Late` phase partitions compute exact `decay_index = Late - Early`. |
| **7** | **Deterministic Drill Convergence & Bounds** | For all 6 `DrillArchetype`s across 100 seeds, `find_drill_deal` terminates within `<= 4096` attempts, produces zero `ToiTrang` hands, preserves 52 unique cards, and repeats bit-for-bit for identical `(base_seed, archetype)`. |
