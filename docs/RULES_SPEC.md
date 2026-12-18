# Tiến Lên Miền Nam — Formal Competitive Rule & Engine Contract

**Crate target:** `crates/tienlen-core` (zero external dependencies, `#![forbid(unsafe_code)]`, deterministic).
**Purpose:** Single source of truth for card representation, move validation, cut/chain mechanics, scoring, state machine transitions, and the strict anti-cheat AI boundary.

---

## 1. Card & Bitmask Representation

A standard 52-card deck is indexed as `card_id: u8` in `0..52`, ordered strictly by single-card competitive strength (`3♠` weakest to `2♥` strongest).

```text
card_id = rank * 4 + suit
rank    = card_id >> 2      // 0..=12
suit    = card_id & 0b11    // 0..=3
```

### 1.1 Rank & Suit Encoding

| `rank` | Face | Notes | `suit` | Symbol | Vietnamese | Color |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `0` | `3` | Lowest rank (`3♠ = 0` is weakest card) | `0` | `♠` | Bích (Spades) | Black |
| `1` | `4` | | `1` | `♣` | Chuồn / Tép (Clubs) | Black |
| `2` | `5` | | `2` | `♦` | Rô (Diamonds) | Red |
| `3` | `6` | | `3` | `♥` | Cơ (Hearts) | Red |
| `4` | `7` | | | | | |
| `5` | `8` | | | | | |
| `6` | `9` | | | | | |
| `7` | `10` | | | | | |
| `8` | `J` | | | | | |
| `9` | `Q` | | | | | |
| `10` | `K` | | | | | |
| `11` | `A` | Highest rank allowed in Straights / ConsecutivePairs | | | | |
| `12` | `2` | "Heo"; excluded from Straights & ConsecutivePairs (`2♥ = 51`) | | | | |

### 1.2 `CardMask` (`u64` Bitmask)

`CardMask(pub u64)` stores any subset of cards in bits `0..=51`; bits `52..=63` **must always be `0`**.

```rust
pub const DECK_LEN: usize = 52;
pub const FULL_DECK_MASK: u64 = (1u64 << 52) - 1; // 0x000F_FFFF_FFFF_FFFF
pub const THREE_SPADES_BIT: u64 = 1u64 << 0;
pub const TWOS_MASK: u64 = 0b1111u64 << (12 * 4); // bits 48..=51
pub const BLACK_TWOS_MASK: u64 = (1u64 << 48) | (1u64 << 49); // 2♠, 2♣
pub const RED_TWOS_MASK: u64 = (1u64 << 50) | (1u64 << 51);   // 2♦, 2♥
pub const RED_CARDS_MASK: u64 = 0x000C_CCCC_CCCC_CCCC;   // suits ♦ (2), ♥ (3)
pub const BLACK_CARDS_MASK: u64 = 0x0003_3333_3333_3333; // suits ♠ (0), ♣ (1)
pub const NON_TWOS_MASK: u64 = FULL_DECK_MASK & !TWOS_MASK;

#[inline]
pub const fn rank_mask(rank: u8) -> u64 {
    0b1111u64 << (rank * 4)
}

#[inline]
pub const fn card_bit(card_id: u8) -> u64 {
    1u64 << card_id
}

#[inline]
pub const fn high_card(mask: u64) -> u8 {
    // Requires mask != 0
    (63 - mask.leading_zeros()) as u8
}
```

**Core Bitmask Invariant:** Because `card_id = rank * 4 + suit`, the highest `card_id` in any valid combo bitmask (`63 - mask.leading_zeros()`) is **simultaneously** the card of highest rank and (among cards of that highest rank) highest suit.

---

## 2. Deterministic RNG & Deal

To keep `crates/tienlen-core` zero-dependency and bit-reproducible across platforms:
1. Seeded PRNG: `SplitMix64` (state initialization) feeding `Xoshiro256PlusPlus` (or deterministic `SplitMix64` stream) with `seed: u64`.
2. Fisher-Yates shuffle over `[0u8, 1, ..., 51]` from `i = 51` down to `1` selecting `j = rng.next_u64() % (i + 1) as u64` (or Lemire unbiased bounded multiplication).
3. Deal slices `deck[0..13]`, `deck[13..26]`, `deck[26..39]`, `deck[39..52]` into `hands[0..4]` as `CardMask`s.
4. Seat `PlayerId(0..=3)` rotates clockwise: `next(p) = (p + 1) & 3`.

---

## 3. Combo Classes & Normal Beat Rules

### 3.1 Definitions of the 6 Combo Classes

```rust
pub type PlayerId = u8; // 0..=3

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ComboKind {
    Single,
    Pair,
    Triple,
    Quad,
    Straight(u8),         // len in 3..=12
    ConsecutivePairs(u8), // num_pairs in 3..=6
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Combo {
    pub kind: ComboKind,
    pub mask: CardMask,
    pub high_card: u8, // 0..=51
}
```

Let `count = mask.count_ones() as u8`, `rank_count(mask, r) = ((mask >> (r * 4)) & 0b1111).count_ones()`.

| Class | `ComboKind` | Card Count | Structural Validity Conditions | `high_card` Definition |
| :--- | :--- | :--- | :--- | :--- |
| **1. Single** | `Single` | `1` | Any 1 card (`0..=51`). | That card's `card_id`. |
| **2. Pair** | `Pair` | `2` | Exactly 1 rank `r in 0..=12` with `rank_count == 2`. | `r * 4 + max_suit`. |
| **3. Triple** | `Triple` | `3` | Exactly 1 rank `r in 0..=12` with `rank_count == 3`. | `r * 4 + max_suit`. |
| **4. Quad** | `Quad` | `4` | Exactly 1 rank `r in 0..=12` with `rank_count == 4`. | `r * 4 + 3` (`max_suit = 3`). |
| **5. Straight** | `Straight(len)` | `len` (`3..=12`) | Contiguous ranks `[s .. s + len - 1]` with `s + len - 1 <= 11` (**rank `2` forbidden**); `rank_count == 1` for each rank in range, `0` outside. | `(s + len - 1) * 4 + suit_of_top_rank`. |
| **6. Consecutive Pairs** | `ConsecutivePairs(len)` | `2 * len` (`len in 3..=6`, i.e., `6, 8, 10, 12` cards) | Contiguous ranks `[s .. s + len - 1]` with `s + len - 1 <= 11` (**rank `2` forbidden**); `rank_count == 2` for each rank in range, `0` outside. | `(s + len - 1) * 4 + max_suit_of_top_rank`. |

**Forbidden Structures (Always Illegal):**
- Any Straight or ConsecutivePairs containing rank `12` (`2`), e.g. `A-2-3`, `Q-K-A-2`, `KK-AA-22`, `22-33-44`.
- `ConsecutivePairs` of length `2` (e.g. `3♠3♣ 4♠4♣` is invalid; minimum length is `3` pairs = `6` cards).
- Any disjoint multi-combo play (e.g. two unlinked pairs, pair + single).

### 3.2 Normal Dominance (Same-Class Beat)

Given current table combo `prev` and candidate combo `next`:
If `next.kind == prev.kind` (including matching `len` for `Straight(len)` and `ConsecutivePairs(len)`):

```text
normal_beats(next, prev) <==> (next.kind == prev.kind) && (next.high_card > prev.high_card)
```

**Explicit Suit Tie-Breaker Verification:**
- **Single:** `7♦ > 7♣`; `2♥ > 2♦ > 2♣ > 2♠`.
- **Pair:** Compared by rank first; equal rank broken by the **higher suit in the pair** (`7♠ 7♥` has `high_card = 7♥`, which beats `7♣ 7♦` with `high_card = 7♦`). In a single 52-card deck, two disjoint pairs of equal rank never share their max suit.
- **Triple:** Two disjoint Triples in a 52-card deck cannot share rank; `next.rank > prev.rank <=> next.high_card > prev.high_card`.
- **Quad:** Two disjoint Quads cannot share rank; `next.rank > prev.rank <=> next.high_card > prev.high_card`.
- **Straight(`len`):** Same `len` required (`Straight(4)` cannot beat `Straight(3)`). Compared by top rank first; **equal top rank is broken solely by the suit of the highest-ranked card** (`3♥-4♠-5♦` has `high_card = 5♦`, which beats `3♠-4♥-5♣` with `high_card = 5♣` — suits on `3` and `4` are ignored).
- **ConsecutivePairs(`len`):** Same `len` required (unless cutting via Section 4). Compared by top pair's rank first; **equal top rank is broken solely by the higher suit of the top pair** (`3♠3♣-4♠4♣-5♦5♥` has `high_card = 5♥`, which beats `3♥3♦-4♥4♦-5♠5♣` with `high_card = 5♣`).

---

## 4. Cut ("Chặt") & Chained Cut ("Chặt Chồng") Specification

### 4.1 Complete Cut Matrix

Cross-class dominance (`next.kind != prev.kind`) and bomb-on-bomb cuts are **strictly limited** to the table below. Any cell marked `—` is **illegal**.

| Incoming `next` \ Table `prev` | `Single(2)` | `Pair(2)` | `ConsecutivePairs(3)` | `Quad` | `ConsecutivePairs(4)` | `ConsecutivePairs(5)` | `ConsecutivePairs(6)` | Any other combo (`3..A`, `Triple(2)`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **`Single(2)`** | `high_card >` (Normal) | — | — | — | — | — | — | Normal if `prev == Single(<2)` |
| **`Pair(2)`** | — | `high_card >` (Normal) | — | — | — | — | — | Normal if `prev == Pair(<2)` |
| **`ConsecutivePairs(3)`** | **CUT** | — | **CUT** if `high_card >` | — | — | — | — | — |
| **`Quad`** | **CUT** | **CUT** | **CUT** | **CUT** if `high_card >` | — | — | — | — |
| **`ConsecutivePairs(4)`** | **CUT** | **CUT** | **CUT** | **CUT** | **CUT** if `high_card >` | — | — | — |
| **`ConsecutivePairs(5)`** | **CUT** | **CUT** | **CUT** | **CUT** | **CUT** | **CUT** if `high_card >` | — | — |
| **`ConsecutivePairs(6)`** | **CUT** | **CUT** | **CUT** | **CUT** | **CUT** | **CUT** | **CUT** if `high_card >` | — |

*(All other same-class beats — `Single(<2)`, `Pair(<2)`, `Triple(3..=2)`, and `Straight(len)` — follow §3.2.)*

**Key Matrix Invariants:**
1. **`Triple(2)` (`2♠ 2♣ 2♦`)** cannot be cut by `3-Pairs`, `Quad`, or `4-Pairs` (nor any `ConsecutivePairs`).
2. **`ConsecutivePairs(3)`** cuts **Single `2` only**; it **cannot** cut `Pair(2)`.
3. **`Quad`** cuts `Single(2)`, `Pair(2)`, `ConsecutivePairs(3)`, and lower `Quad`.
4. **`ConsecutivePairs(4)`** cuts `Single(2)`, `Pair(2)`, `ConsecutivePairs(3)`, `Quad`, and lower `ConsecutivePairs(4)`.
5. **`ConsecutivePairs(5)` / `ConsecutivePairs(6)`** (only playable in-trick if instant-win is disabled or failed) strictly dominate all smaller bombs and `2`/`22`, and inherit the `four_pairs_no_turn_needed` privilege (`len >= 4`).

### 4.2 Exact `is_cut` Classification

A play `next` following an existing table combo `Some(prev)` triggers a **Cut (`Chặt`)** if and only if:

```rust
let is_cut = prev.is_some()
    && matches!(next.kind, ComboKind::Quad | ComboKind::ConsecutivePairs(_));
```

- Leading a bomb (`Quad` or `ConsecutivePairs`) onto an **empty trick** (`prev == None`) is a **normal free lead**, **not** a Cut (`is_cut == false`).
- Beating `2♠` with `2♥`, or `2♠ 2♣` with `2♦ 2♥`, is a **normal beat** (`is_cut == false`) and creates **zero** cut penalty.
- Beating a bomb with an equal-or-higher-tier bomb (e.g., `44-55-66` over `33-44-55`, or `Quad 9` over `Quad 4`) **is** a Cut (`is_cut == true`).

### 4.3 Chained Cut ("Chặt Chồng") Penalty Transfer

Each trick maintains `pending_cut: Option<PendingCut>`:

```rust
pub struct PendingCut {
    pub current_victim: PlayerId, // Player whose combo was most recently cut
    pub current_cutter: PlayerId, // Player who executed the most recent cut
    pub accumulated_penalty: i32, // Sum of cut_value() of every cut combo in this trick's chain
}
```

Where `cut_value(combo)` is:
- `Single(2♠ | 2♣)` -> `config.penalties.black_2` (`3`)
- `Single(2♦ | 2♥)` -> `config.penalties.red_2` (`6`)
- `Pair(2s)` -> sum of the two cards' `2` values (`2♠2♣ = 6`, black+red `= 9`, `2♦2♥ = 12`)
- `ConsecutivePairs(3)` -> `config.penalties.three_pairs` (`6`)
- `Quad` -> `config.penalties.quad` (`10`)
- `ConsecutivePairs(4)` -> `config.penalties.four_pairs` (`12`)
- `ConsecutivePairs(5)` -> `config.penalties.five_pairs` (`16`)
- `ConsecutivePairs(6)` -> `config.penalties.six_pairs` (`20`)

**Transition on Cut (`is_cut == true`):**
Suppose `player` plays `next` cutting `prev` (played by `prev_player`):
- If `pending_cut` is `None`:
  ```text
  pending_cut = Some(PendingCut {
      current_victim: prev_player,
      current_cutter: player,
      accumulated_penalty: cut_value(prev),
  })
  ```
- If `pending_cut` is `Some(pc)` (note invariant: `pc.current_cutter == prev_player` always):
  **The previous victim is completely absolved**, and the accumulated penalty transfers forward to `prev_player`:
  ```text
  pending_cut = Some(PendingCut {
      current_victim: prev_player,
      current_cutter: player,
      accumulated_penalty: pc.accumulated_penalty + cut_value(prev),
  })
  ```
- **Settlement:** `pending_cut` settles **exactly once** when the trick closes (or immediately if `player` empties their hand on that cut — see Section 7.2):
  ```text
  scores[pc.current_victim] -= pc.accumulated_penalty;
  scores[pc.current_cutter] += pc.accumulated_penalty;
  ```
  Because `player != prev_player`, `current_victim != current_cutter` always holds. Net delta is strictly `0`.

### 4.4 Trick Pass-Lock (`trick_passed_mask`) & `four_pairs_no_turn_needed`

- `trick_passed_mask: u8` is a 4-bit mask (`bit p = 1 << p`). It starts at `0` at the beginning of each trick.
- **Pass-Lock:** When player `p` executes `Action::Pass` during normal trick play, `trick_passed_mask |= 1 << p`. Once set, `p` is skipped in clockwise turn rotation and **cannot** play any normal combo (including `Single`, `Pair`, `Triple`, `Straight`, `3-Consecutive-Pairs`, or `Quad`) for the remainder of that trick.
- **Exception (`config.four_pairs_no_turn_needed == true`):**
  A `ConsecutivePairs(len)` with `len >= 4` (`4-Pairs`, `5-Pairs`, `6-Pairs`) does **not** require a turn and **bypasses `trick_passed_mask`**:
  1. **Mid-Trick Out-of-Turn Cut:** Whenever `trick.current_combo` is cuttable by `ConsecutivePairs(len >= 4)`, any active player `p != trick.last_player` (even if `(trick_passed_mask & (1 << p)) != 0` and even if `p != current_turn`) who holds a legal cutting `ConsecutivePairs(>= 4)` may immediately execute that cut (`try_out_of_turn_cut(p, combo)`).
     - In sequential simulation mode (`next_actor()`), if `p` is not `current_turn` and has not yet declined `combo_seq` mid-trick, `CutInterrupt` may optionally be queried or `TrickCloseCutWindow` is triggered before closing (see Section 7.2 for exact sequential protocol without leaking info!).
  2. **Trick-Close Cut Window (When All Other Active Players Passed):**
     Suppose `(trick_passed_mask | (1 << trick.last_player)) & active_mask == active_mask` (every other active player has passed).
     Before awarding the trick to `trick.last_player`:
     - If `config.four_pairs_no_turn_needed == true` AND `trick.current_combo` is cuttable by `ConsecutivePairs(>= 4)`:
       - Check in clockwise order from `(trick.last_player + 1) & 3` for any active player `p != trick.last_player` who holds a legal cutting `ConsecutivePairs(>= 4)` and has `(cut_declined_mask & (1 << p)) == 0`.
       - Enter `TrickPhase::TrickCloseCutWindow { candidate: p }`.
       - `p` may either **Play** the cutting `ConsecutivePairs(>= 4)` (which updates `trick.last_player = p`, resets `cut_declined_mask = 0`, increments `combo_seq`, chains any cut, and resumes `TrickPhase::Normal` from the next active non-passed player — note that `prev_player` is NOT in `trick_passed_mask`, so `prev_player` may respond!) OR **Decline** (`Action::DeclineCutWindow`, setting `cut_declined_mask |= 1 << p`, **silent in `PublicObservation`**).
     - Once no eligible un-declined candidate remains, the trick closes normally.
  - **When `config.four_pairs_no_turn_needed == false`:** `ConsecutivePairs(>= 4)` retains its full Cut Matrix strength, but is strictly bound to normal clockwise turns and blocked by `trick_passed_mask`.

---

## 5. Game Modes, `RuleConfig`, Instant Win, & Zero-Sum Scoring

### 5.1 `RuleConfig` Definition

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameMode {
    /// Primary competitive mode: round ends when 1st player empties hand.
    DemLa,
    /// Secondary mode: continues until 3 players finish (1st, 2nd, 3rd, 4th).
    NhatNhiBaBet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PenaltyTable {
    pub black_2: i32,     // Default: 3  (2♠, 2♣)
    pub red_2: i32,       // Default: 6  (2♦, 2♥)
    pub three_pairs: i32, // Default: 6  (3 Đôi thông)
    pub quad: i32,        // Default: 10 (Tứ quý)
    pub four_pairs: i32,  // Default: 12 (4 Đôi thông)
    pub five_pairs: i32,  // Default: 16 (5 Đôi thông, if playable)
    pub six_pairs: i32,   // Default: 20 (6 Đôi thông, if playable)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleConfig {
    pub game_mode: GameMode,                    // Default: GameMode::DemLa
    pub must_play_3_spades_first_game: bool,    // Default: true
    pub forbid_ending_with_2: bool,             // Default: false (true = Cấm về 2)
    pub four_pairs_no_turn_needed: bool,        // Default: true  (4 đôi thông chặt không cần vòng)
    pub enable_toi_trang: bool,                 // Default: true
    pub toi_trang_quad_3_first_game: bool,      // Default: false
    pub toi_trang_same_color: bool,             // Default: false (13 cards all red or all black)
    pub penalties: PenaltyTable,
}
```

### 5.2 Instant-Win ("Tới Trắng") Conditions & Precedence

Evaluated **only once at deal** (`turn 0`, before any move) when `config.enable_toi_trang == true`.
If one or more players qualify, the round **terminates immediately** (bypassing `must_play_3_spades_first_game`) and awards the win to the highest-priority qualifier.

**Precedence Hierarchy (`ToiTrangKind`, Tier 1 = Highest):**

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ToiTrangKind {
    SixConsecutivePairs = 1,
    FourTwos = 2,
    DragonStraight = 3,
    FiveConsecutivePairs = 4,
    SixPairs = 5,
    FourThreesFirstGame = 6,
    SameColor = 7,
}
```

| Priority | Variant | Bitmask Condition on 13-card `hand` | Config Gate |
| :---: | :--- | :--- | :--- |
| `1` | `SixConsecutivePairs` | Exists `s in 0..=6`: all 6 ranks `s..s+6` have `rank_count >= 2` (12 cards). | Always if `enable_toi_trang` |
| `2` | `FourTwos` | `(hand & TWOS_MASK) == TWOS_MASK` (`rank_count(12) == 4`). | Always if `enable_toi_trang` |
| `3` | `DragonStraight` | All 12 ranks `0..=11` (`3..=A`) have `rank_count >= 1`. | Always if `enable_toi_trang` |
| `4` | `FiveConsecutivePairs` | Exists `s in 0..=7`: all 5 ranks `s..s+5` have `rank_count >= 2` (10 cards). | Always if `enable_toi_trang` |
| `5` | `SixPairs` | `sum_{r=0..=12} (rank_count(hand, r) / 2) >= 6` (a Quad counts as 2 pairs, Triple as 1 pair). | Always if `enable_toi_trang` |
| `6` | `FourThreesFirstGame` | `is_first_game && rank_count(hand, 0) == 4`. | `toi_trang_quad_3_first_game` |
| `7` | `SameColor` | `(hand & RED_CARDS_MASK) == hand` or `(hand & BLACK_CARDS_MASK) == hand`. | `toi_trang_same_color` |

*(If a single hand matches multiple categories, it uses its highest-priority category.)*

**Multi-Player Tie-Breaker:**
If two or more players hold `ToiTrang` simultaneously:
1. Smaller Priority number wins (`Tier 1` beats `Tier 2`, etc.).
2. Equal Priority tier is broken by smallest **clockwise distance from `starting_player`**: `(player - starting_player + 4) & 3` (`0` wins over `1`, `2`, `3`).

### 5.3 `forbid_ending_with_2` & Deadlock Safety

When `config.forbid_ending_with_2 == true`:
1. Any play `combo` where `combo.mask == hands[player]` AND `(combo.mask & TWOS_MASK) != 0` is **illegal** (applies to `Single(2)`, `Pair(2)`, `Triple(2)`, `Quad(2)`).
2. Playing a `2` while still retaining `>= 1` card (`(hands[player] & !combo.mask) != 0`, including playing a single `2` from `[2♠, 2♣]`) remains legal.
3. **Stuck-on-2s Free-Lead Escape (Zero-Deadlock Guarantee):**
   If a player has a **free lead** (`trick.current_combo == None`) and holds a **single rank-`2` card** (`hands[player].len() == 1 && (hands[player].0 & TWOS_MASK) != 0`), they have zero legal card plays; therefore `Action::Pass` becomes legal on that free lead, passing free lead clockwise to the next active player and incrementing `consecutive_lead_passes`. (A player holding 2..=4 rank-`2` cards must play a `Single(2)` first until down to a single `2`.)
   - If `consecutive_lead_passes == active_player_count` (meaning **every** active player holds a single rank-`2` card — e.g. `P0=[2♠], P1=[2♣], P2=[2♦], P3=[2♥]`), the round terminates immediately as a **Stuck-on-2s Resolution**:
     - Remaining active players are ordered from best to worst by `(thoi_penalty(hand), hand.count_ones(), high_card(hand))` ascending (tie-broken by clockwise distance from `current_turn`).
     - In `DemLa`, the best-ranked player takes the win over the remaining active players using normal remaining-card + `thoi` rules; in `NhatNhiBaBet`, remaining active players fill the remaining placement slots in that order (with `Bét` paying `Thối 2`). This guarantees every non-terminal state has `>= 1` legal move and every round terminates in finite steps.

### 5.4 Non-Overlapping `Thối 2 / Hàng` Penalty Calculation

At round end, a losing player's remaining `hand: CardMask` incurs **Thối** penalty without double-counting shared cards:

1. **Rank `2` (`r = 12`):** Each remaining `2` card is scored individually (`black_2 = 3` per `2♠/2♣`, `red_2 = 6` per `2♦/2♥`).
2. **Ranks `3..=A` (`r in 0..=11`) — Exact Maximum-Weight Card-Disjoint Packing:**
   Because a 13-card hand can overlap (e.g., `3333-44-55-66` yields either `4-Pairs = 12` OR `Quad 3 + 3-Pairs = 10 + 6 = 16`), `thoi_bombs_penalty(hand)` computes the **maximum penalty sum** over all **card-disjoint** subsets of `Quad(r)` and `ConsecutivePairs(k in 3..=6)` within `hand & NON_TWOS_MASK`:
   - `Quad(r)` consumes 4 cards of rank `r` and adds `penalties.quad` (`10`).
   - `ConsecutivePairs(k)` starting at `r` (`r + k <= 12`) consumes 2 cards from each rank `r .. r+k` and adds `penalties.consecutive_pairs(k)`.
   - Exact O(12) DP over ranks `0..=11` runs in `< 100 ns` and guarantees zero double-counting and maximum fairness.

### 5.5 Exact Zero-Sum Scoring Tables

All mid-round `Chặt / Chặt chồng` transfers `public_scores_delta[4]` are strictly zero-sum and carry into the final round payoff `round_scores[4] = public_scores_delta + end_of_round_deltas`.

#### Mode A: `DemLa` (Primary Competitive Mode)

| End Condition | Loser `i != winner` Pays Winner | Winner Receives |
| :--- | :--- | :--- |
| **Instant Win (`ToiTrang`)** | `26` (`2 * 13` flat; **no extra `Thối 2/Hàng`**) | `+78` (`3 * 26`) |
| **Normal Finish, `cards_left[i] in 1..=12`** | `cards_left[i] + thoi_penalty(hand[i])` | `Sum_{i != w} loser_pay[i]` |
| **Cóng (`cards_left[i] == 13`)** | `26 + thoi_penalty(hand[i])` (`2 * 13 + thối`) | `Sum_{i != w} loser_pay[i]` |

#### Mode B: `NhatNhiBaBet` (Secondary Mode)

Base stakes are scaled by `3` so one `Black 2` (`3`) equals `Nhì–Ba` (`3`) and one `Red 2` (`6`) equals `Nhất–Bét` (`6`):

| End Condition | `Nhất` (1st) | `Nhì` (2nd) | `Ba` (3rd) | `Bét` (4th) |
| :--- | :---: | :---: | :---: | :---: |
| **Instant Win (`ToiTrang`)** | `+36` (`3 * 12`) | `-12` (loser) | `-12` (loser) | `-12` (loser) |
| **Normal Finish (`cards_left[Bét] < 13`)** | `+6 + thoi(Bét)` | `+3` | `-3` | `-6 - thoi(Bét)` |
| **Cóng on Bét (`cards_left[Bét] == 13`)** | `+12 + thoi(Bét)` | `+3` | `-3` | `-12 - thoi(Bét)` |

*(In `NhatNhiBaBet`, `1st`, `2nd`, and `3rd` finish with `0` cards; only `4th (Bét)` holds cards when the round ends.)*

**Zero-Sum Invariant:** In all modes and all terminal conditions (including cuts, chained cuts, `Cóng`, `Thối`, `Tới Trắng`, and Stuck-on-2s), `round_scores.iter().sum::<i32>() == 0`.

---

## 6. Strict Anti-Cheat Interface Contract (`AiView` / `PublicObservation`)

The AI engine (`crates/tienlen-ai`) must **never** receive `&GameState`, RNG seeds, deck arrays, or any data structure containing opponent card masks. All AI agents must implement:

```rust
pub trait AiAgent {
    fn choose_action(&mut self, view: &AiView) -> Action;
}
```

### 6.1 Exact Field-by-Field Definition

```rust
/// Complete information accessible to an AI agent at a decision point.
/// INVARIANT: Contains ZERO bits from any opponent's private hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiView {
    /// Seat controlled by the querying agent (0..=3).
    pub viewer: PlayerId,
    /// Querying agent's private cards ONLY (`hands[viewer]`).
    pub my_hand: CardMask,
    /// Shared table state observable identically by all 4 seats.
    pub public: PublicObservation,
    /// Exact legal actions for `viewer` (pure function of `viewer`, `my_hand`, `public`).
    pub legal_actions: Vec<Action>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicObservation {
    pub config: RuleConfig,
    pub is_first_game: bool,
    pub starting_player: PlayerId,
    /// Active decision seat (`viewer` when `AiView` is passed to `choose_action`).
    pub current_turn: PlayerId,
    pub phase: PublicPhase,
    /// Publicly visible card counts (`0..=13`) for seats `0..=3`.
    pub hand_counts: [u8; 4],
    /// Order in which players emptied their hands (max 1 entry in DemLa, up to 3 in NhatNhiBaBet).
    pub finished_order: Vec<PlayerId>,
    /// Bitmask of ALL cards already played onto the table in this round.
    /// Enables exact unseen-card set: `FULL_DECK_MASK & !my_hand.0 & !played_cards_mask.0`.
    pub played_cards_mask: CardMask,
    /// Current active trick state, or `None` on a free lead.
    pub current_trick: Option<PublicTrickState>,
    /// Cumulative public score deltas from settled cuts/chained cuts so far this round.
    pub public_scores_delta: [i32; 4],
    /// Ordered log of strictly public events (never silent cut declines or hidden checks).
    pub event_history: Vec<PublicEvent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublicPhase {
    Playing,
    /// Exposed ONLY to the `candidate` player holding a legal 4+ pairs cut.
    /// Opponents NEVER observe that another player entered or declined CutWindow.
    CutWindow,
    Terminal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PublicTrickState {
    pub combo: Combo,
    pub last_player: PlayerId,
    /// 4-bit mask of players who publicly passed in this trick.
    pub passed_mask: u8,
    pub pending_cut: Option<PendingCut>,
    pub combo_seq: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublicEvent {
    ComboPlayed {
        player: PlayerId,
        combo: Combo,
        is_cut: bool,
    },
    Passed {
        player: PlayerId,
    },
    CutSettled {
        victim: PlayerId,
        cutter: PlayerId,
        amount: i32,
    },
    TrickWon {
        trick_winner: PlayerId,
        next_leader: PlayerId,
    },
    PlayerFinished {
        player: PlayerId,
        placement: u8, // 1, 2, or 3
    },
    ToiTrangWon {
        winner: PlayerId,
        kind: ToiTrangKind,
        revealed_hand: CardMask, // Revealed publicly at round termination
    },
}
```

### 6.2 Compile-Time & Information-Set Anti-Cheat Guarantees

1. **Private Engine Isolation:** `GameState.hands: [CardMask; 4]`, `GameState.rng_seed`, and `GameState.cut_declined_mask` are private fields inside `tienlen_core::engine` and do **not** exist in `AiView`, `PublicObservation`, or any public getter accessible from `tienlen-ai`.
2. **Determinization Indistinguishability Invariant:** For any two valid states `S1` and `S2` sharing `S1.hands[v] == S2.hands[v]`, identical `hand_counts`, and identical `event_history`, where `S2` permutes only unseen opponent cards (`FULL_DECK_MASK & !hands[v] & !played_cards_mask`) consistently with `hand_counts` and deal invariants, **`S1.ai_view(v) == S2.ai_view(v)` bit-for-bit**.
3. **Zero Silent Side-Channel Leakage:**
   - If player `A` declines `CutWindow` (`Action::DeclineCutWindow`), **zero** events are pushed to `event_history`, `public_scores_delta` is unchanged, and other players' `AiView`s never reflect that `A` had `4-Pairs`.
   - `legal_actions` is computed purely from `(viewer, my_hand, &public)` — verifying zero dependency on `hands[other]`.

---

## 7. State Machine & Critical Edge Cases

### 7.1 `Action` Enum

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Play(Combo),
    Pass,
    /// Only legal inside TrickPhase::TrickCloseCutWindow (or CutInterrupt); silent to PublicObservation.
    DeclineCutWindow,
}
```

### 7.2 Step & Turn Resolution Order

1. **Round Start:** Deal 13 cards each. If `enable_toi_trang`, resolve `ToiTrang`; if triggered, emit `ToiTrangWon`, settle `round_scores`, transition to `Terminal`.
2. **First Move:**
   - Set `current_turn = starting_player` (holder of `3♠` when `must_play_3_spades_first_game && is_first_game`).
   - On turn 0 with `must_play_3_spades_first_game && is_first_game`, `Action::Play(combo)` is legal only if `(combo.mask & THREE_SPADES_BIT) != 0`; `Action::Pass` is illegal.
3. **Normal Play (`Play(combo)`):**
   - Remove `combo.mask` from `hands[p]`, add to `played_cards_mask`, reset `consecutive_lead_passes = 0`, reset `cut_declined_mask = 0`, increment `combo_seq`.
   - Update `pending_cut` if `is_cut && is_active(prev_player)` (Section 4.3); in `NhatNhiBaBet`, playing a bomb onto an already-finished seat's final combo captures the trick without charging a cut penalty against the finished seat.
   - **Check Player Finish (`hands[p] == 0`):**
     - Record `p` in `finished_order`, emit `PlayerFinished`.
     - If `pending_cut` is active with `current_cutter == p`, settle `pending_cut` immediately (`victim` pays `p`, `pending_cut = None`) so finished players cannot be penalized retroactively.
     - **If `game_mode == DemLa`** (or `finished_order.len() == 3` in `NhatNhiBaBet`): compute end-of-round `Cóng` + `Thối` deltas, add `public_scores_delta`, transition to `Terminal`.
     - **If `game_mode == NhatNhiBaBet` and `< 3` players finished:**
       - Remaining active players (`active_mask & !(1 << p)`) still act if not already passed on this trick!
       - If all remaining active players have already passed (or pass subsequently), trick closes and **the next active clockwise player from `p`** receives the free lead!
   - **Advance Turn (if round not Terminal):**
     - Find next active player clockwise not in `trick_passed_mask` (excluding `trick.last_player` unless checking trick close).
     - If an active non-passed player exists -> `current_turn = that_player`.
     - If **all** other active players are in `trick_passed_mask` -> run **Trick-Close Cut Window check** (Section 4.4); if an eligible active player with `ConsecutivePairs(>= 4)` exists, enter `TrickCloseCutWindow`; otherwise close the trick.
4. **Trick Close:**
   - Settle `pending_cut` if `Some`.
   - Choose `next_leader = if is_active(trick.last_player) { trick.last_player } else { next_active_clockwise(trick.last_player) }`.
   - Clear `current_trick = None`, `trick_passed_mask = 0`, `cut_declined_mask = 0`, emit `TrickWon`.
   - `current_turn = next_leader` (free lead!).

### 7.3 Explicit Edge-Case Verification Matrix

| # | Edge Case | Exact Rule Behavior |
| :---: | :--- | :--- |
| **1** | **Player goes out while others passed (`NhatNhiBaBet`)** | Suppose `P0` passed, `P1` passed, `P2` plays last card `A♥` (`hand == 0`) while `P3` has not passed. `P2` finishes (1st). `P3` still gets a turn to play `2♠` (to capture lead or shed `2`) or `Pass`. Once `P3` passes (or immediately if `P3` had already passed), all active players other than `P2` have passed -> trick closes, and **`next_active_clockwise(P2)` (`P3`) gets the free lead**. |
| **2** | **Finished players in turn & pass checks (`NhatNhiBaBet`)** | Finished seats (`finished_mask`) are skipped in all turn advances and excluded from `active_mask`. Only `active_mask` bits count toward trick pass-completion (`(trick_passed_mask \| (1 << last_player)) & active_mask == active_mask`). |
| **3** | **4-Pairs cutting out-of-turn mid-trick (`four_pairs_no_turn_needed = true`)** | `P0` plays `2♦`; `P1` (next clockwise) holds 1 card (`2♥`). Before `P1` plays `2♥` to win, `P2` (holding `4-Pairs`, even if `P2` previously passed in this trick!) may execute an out-of-turn `Play(4-Pairs)` via `try_out_of_turn_cut` (or `CutInterrupt`), cutting `P0`'s `2♦` and blocking `P1`. |
| **4** | **4-Pairs cutting when all others passed (`four_pairs_no_turn_needed = true`)** | `P0` leads `K♠`, `P1` passes (`passed_mask = {1}`), `P2` plays `2♠`, `P3` passes, `P0` passes. All other players are in `passed_mask`. Before `P2` wins the trick, `TrickCloseCutWindow` queries `P1` (clockwise from `P2`). `P1` plays `4-Pairs` -> cuts `P2`'s `2♠` (`pending_cut: P0 safe, victim = P2, cutter = P1, penalty = 3`). Since `P2` is NOT in `passed_mask`, `P2` now gets a turn (and could even over-cut with a higher `4-Pairs`, or pass to give `P1` the win + free lead!). |
| **5** | **Chained cut ("Chặt chồng") penalty transfer** | `P0` plays `2♥` (`6`) -> `P1` cuts with `33-44-55` (`victim = P0, acc = 6`) -> `P2` cuts with `Quad 8` (`P0` absolved, `victim = P1, acc = 6 + 6 = 12`) -> `P3` cuts with `44-55-66-77` (`P1` absolved, `victim = P2, acc = 12 + 10 = 22`). All pass -> `P2` pays `P3` `22` units; `P0` and `P1` pay `0`. |
| **6** | **Cutting on a free lead vs normal beat** | Leading `33-44-55` on an empty table has `is_cut = false` (`pending_cut = None`). Beating `2♠` with `2♥` has `is_cut = false` (`pending_cut = None`). Over-cutting `33-44-55` with `44-55-66` has `is_cut = true` (`acc += 6`). |
| **7** | **Tie-breaker on Straight / ConsecutivePairs** | `3♥-4♥-5♠` vs `3♠-4♣-5♦`: same length `3`, max rank `5` tied; `5♦ > 5♠`, so `3♠-4♣-5♦` wins. `33-44-5♠5♥` vs `33-44-5♣5♦`: `5♥ > 5♦`, so `33-44-5♠5♥` wins. |
| **8** | **Overlapping `Thối` cards at round end** | Loser holds `3♠3♣3♦3♥ 4♠4♣ 5♠5♣ 6♠6♣`. Exact card-disjoint DP chooses `Quad 3 (10) + 3-Pairs 44-55-66 (6) = 16` rather than greedy `4-Pairs (12)`. Zero double-counting. |
| **9** | **`forbid_ending_with_2` stuck-on-2s deadlock** | If `forbid_ending_with_2 == true` and free-leader holds only `2`s, `Action::Pass` is legal and passes lead. If all remaining active players hold only `2`s (`consecutive_lead_passes == active_count`), Stuck-on-2s Resolution terminates the round deterministically and zero-sum. |
| **10** | **`ToiTrang` vs `must_play_3_spades_first_game`** | If `P2` holds `Sảnh Rồng` and `P0` holds `3♠` on game 1, `P2` wins immediately via `ToiTrang` before `P0` plays. If `P2` has `FiveConsecutivePairs` and `P0` has `FourTwos`, `P0` wins (`Tier 2 > Tier 4`). |
