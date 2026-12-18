use core::fmt;

use crate::cards::{
    card_name, high_card, low_card, rank_of, suit_of, CardMask, BLACK_TWOS_MASK, FULL_DECK_MASK,
    NON_TWOS_MASK, RED_CARDS_MASK, BLACK_CARDS_MASK, RED_TWOS_MASK, THREE_SPADES_BIT, TWOS_MASK,
};
use crate::rules::{PenaltyTable, RuleConfig};

/// Maximum legal moves in any 13-card hand (`486` max combos + `1` Pass = `487 < 512`).
pub const MAX_MOVES: usize = 512;

pub const TAG_SINGLE: u64 = 0;
pub const TAG_PAIR: u64 = 1;
pub const TAG_TRIPLE: u64 = 2;
pub const TAG_QUAD: u64 = 3;
pub const TAG_STRAIGHT: u64 = 4;
pub const TAG_CONSEC_PAIRS: u64 = 5;
pub const TAG_PASS: u64 = 6;
pub const TAG_DECLINE_CUT: u64 = 7;

/// All 6 competitive Tiến Lên Miền Nam combo classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ComboKind {
    Single,
    Pair,
    Triple,
    Quad,
    /// Straight of length `3..=12`, strictly excluding rank `2`.
    Straight(u8),
    /// Consecutive pairs of length `3..=6` (`6, 8, 10, 12` cards), strictly excluding rank `2`.
    ConsecutivePairs(u8),
}

/// Validated card combination with precomputed `high_card`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Combo {
    pub kind: ComboKind,
    pub mask: CardMask,
    pub high_card: u8,
}

/// Player decision inside the engine or `AiAgent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Play(Combo),
    Pass,
    /// Silent decline inside `TrickCloseCutWindow` (invisible to opponents).
    DeclineCutWindow,
}

/// Instant-win categories sorted strictly from highest precedence (`1`) to lowest (`7`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ToiTrangKind {
    SixConsecutivePairs = 1,
    FourTwos = 2,
    DragonStraight = 3,
    FiveConsecutivePairs = 4,
    SixPairs = 5,
    FourThreesFirstGame = 6,
    SameColor = 7,
}

/// Compact 64-bit move representation:
/// - `bits 0..=51`: `CardMask`
/// - `bits 52..=57`: `high_card` (`0..=51`)
/// - `bits 58..=60`: `tag` (`0..=7`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PackedMove(pub u64);

impl PackedMove {
    pub const PASS: Self = Self(TAG_PASS << 58);
    pub const DECLINE_CUT_WINDOW: Self = Self(TAG_DECLINE_CUT << 58);

    #[inline]
    pub const fn pack_combo(kind: ComboKind, mask: u64, high_card: u8) -> Self {
        let tag = match kind {
            ComboKind::Single => TAG_SINGLE,
            ComboKind::Pair => TAG_PAIR,
            ComboKind::Triple => TAG_TRIPLE,
            ComboKind::Quad => TAG_QUAD,
            ComboKind::Straight(_) => TAG_STRAIGHT,
            ComboKind::ConsecutivePairs(_) => TAG_CONSEC_PAIRS,
        };
        Self((mask & FULL_DECK_MASK) | ((high_card as u64 & 0x3F) << 52) | (tag << 58))
    }

    #[inline]
    pub const fn from_combo(combo: Combo) -> Self {
        Self::pack_combo(combo.kind, combo.mask.0, combo.high_card)
    }

    #[inline]
    pub const fn from_action(action: Action) -> Self {
        match action {
            Action::Play(combo) => Self::from_combo(combo),
            Action::Pass => Self::PASS,
            Action::DeclineCutWindow => Self::DECLINE_CUT_WINDOW,
        }
    }

    #[inline]
    pub const fn mask(self) -> CardMask {
        CardMask(self.0 & FULL_DECK_MASK)
    }

    #[inline]
    pub const fn high_card(self) -> u8 {
        ((self.0 >> 52) & 0x3F) as u8
    }

    #[inline]
    pub const fn tag(self) -> u8 {
        ((self.0 >> 58) & 0x07) as u8
    }

    #[inline]
    pub const fn is_pass(self) -> bool {
        self.tag() == TAG_PASS as u8
    }

    #[inline]
    pub const fn is_decline_cut(self) -> bool {
        self.tag() == TAG_DECLINE_CUT as u8
    }

    #[inline]
    pub const fn is_play(self) -> bool {
        self.tag() <= TAG_CONSEC_PAIRS as u8
    }

    #[inline]
    pub const fn to_combo(self) -> Option<Combo> {
        let mask = CardMask(self.0 & FULL_DECK_MASK);
        let hc = self.high_card();
        let kind = match self.tag() as u64 {
            TAG_SINGLE => ComboKind::Single,
            TAG_PAIR => ComboKind::Pair,
            TAG_TRIPLE => ComboKind::Triple,
            TAG_QUAD => ComboKind::Quad,
            TAG_STRAIGHT => ComboKind::Straight(mask.0.count_ones() as u8),
            TAG_CONSEC_PAIRS => ComboKind::ConsecutivePairs((mask.0.count_ones() >> 1) as u8),
            _ => return None,
        };
        Some(Combo {
            kind,
            mask,
            high_card: hc,
        })
    }

    #[inline]
    pub const fn to_action(self) -> Action {
        match self.tag() as u64 {
            TAG_PASS => Action::Pass,
            TAG_DECLINE_CUT => Action::DeclineCutWindow,
            _ => match self.to_combo() {
                Some(c) => Action::Play(c),
                None => Action::Pass,
            },
        }
    }
}

/// Fixed-capacity stack buffer of `PackedMove` (zero heap allocation).
#[derive(Clone, Copy, Debug)]
pub struct MoveList {
    pub items: [PackedMove; MAX_MOVES],
    pub len: u16,
}

impl Default for MoveList {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for MoveList {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl Eq for MoveList {}

impl MoveList {
    #[inline]
    pub const fn new() -> Self {
        Self {
            items: [PackedMove(0); MAX_MOVES],
            len: 0,
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
    }

    #[inline]
    pub fn push(&mut self, m: PackedMove) {
        let idx = self.len as usize;
        debug_assert!(idx < MAX_MOVES);
        if idx < MAX_MOVES {
            self.items[idx] = m;
            self.len += 1;
        }
    }

    #[inline]
    pub fn as_slice(&self) -> &[PackedMove] {
        &self.items[..(self.len as usize).min(MAX_MOVES)]
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn iter(&self) -> core::slice::Iter<'_, PackedMove> {
        self.as_slice().iter()
    }
}

/// Entry table for all 2-card subsets of a 4-bit suit nibble (`0..16`).
#[derive(Clone, Copy, Debug)]
pub struct PairSubmasks {
    pub entries: [(u8, u8); 6], // (4-bit mask, max_suit)
    pub len: u8,
}

/// Entry table for all 3-card subsets of a 4-bit suit nibble (`0..16`).
#[derive(Clone, Copy, Debug)]
pub struct TripleSubmasks {
    pub entries: [(u8, u8); 4], // (4-bit mask, max_suit)
    pub len: u8,
}

const fn build_pair_lut() -> [PairSubmasks; 16] {
    let mut table = [PairSubmasks {
        entries: [(0, 0); 6],
        len: 0,
    }; 16];
    let mut nib = 0usize;
    while nib < 16 {
        let mut len = 0u8;
        let mut b = 1u8;
        while b < 4 {
            if (nib & (1usize << b)) != 0 {
                let mut a = 0u8;
                while a < b {
                    if (nib & (1usize << a)) != 0 {
                        table[nib].entries[len as usize] = ((1u8 << a) | (1u8 << b), b);
                        len += 1;
                    }
                    a += 1;
                }
            }
            b += 1;
        }
        table[nib].len = len;
        nib += 1;
    }
    table
}

const fn build_triple_lut() -> [TripleSubmasks; 16] {
    let mut table = [TripleSubmasks {
        entries: [(0, 0); 4],
        len: 0,
    }; 16];
    let mut nib = 0usize;
    while nib < 16 {
        let mut len = 0u8;
        let mut c = 2u8;
        while c < 4 {
            if (nib & (1usize << c)) != 0 {
                let mut b = 1u8;
                while b < c {
                    if (nib & (1usize << b)) != 0 {
                        let mut a = 0u8;
                        while a < b {
                            if (nib & (1usize << a)) != 0 {
                                table[nib].entries[len as usize] =
                                    ((1u8 << a) | (1u8 << b) | (1u8 << c), c);
                                len += 1;
                            }
                            a += 1;
                        }
                    }
                    b += 1;
                }
            }
            c += 1;
        }
        table[nib].len = len;
        nib += 1;
    }
    table
}

pub const PAIR_LUT: [PairSubmasks; 16] = build_pair_lut();
pub const TRIPLE_LUT: [TripleSubmasks; 16] = build_triple_lut();

/// SWAR exact popcount (`0..=4`) in every 4-bit rank nibble `r in 0..=12`.
#[inline]
pub const fn rank_counts_swar(mask: u64) -> u64 {
    let c1 = mask - ((mask >> 1) & 0x5555_5555_5555_5555);
    (c1 & 0x3333_3333_3333_3333) + ((c1 >> 2) & 0x3333_3333_3333_3333)
}

/// Packs sparse nibble LSBs (`bit 4*r` for `r in 0..=12`) into a dense 13-bit mask (`0..=12`).
#[inline]
pub const fn pack_nibble_bits(mut x: u64) -> u16 {
    x = (x | (x >> 3)) & 0x0303_0303_0303_0303;
    x = (x | (x >> 6)) & 0x000F_000F_000F_000F;
    x = (x | (x >> 12)) & 0x0000_00FF_0000_00FF;
    ((x | (x >> 24)) & 0x1FFF) as u16
}

/// Dense 13-bit mask where bit `r` is `1` iff `mask` has `>= 1` card of rank `r` (`0..=12`).
#[inline]
pub const fn present_ranks13(mask: u64) -> u16 {
    let p = mask | (mask >> 2);
    pack_nibble_bits((p | (p >> 1)) & 0x1111_1111_1111_1111)
}

/// Dense 12-bit mask of non-`2` ranks (`3..=A`) with `>= 1` card.
#[inline]
pub const fn present12(mask: u64) -> u16 {
    present_ranks13(mask) & 0x0FFF
}

/// Dense 12-bit mask of non-`2` ranks (`3..=A`) with `>= 2` cards.
#[inline]
pub const fn pair_ranks12(mask: u64) -> u16 {
    let c = rank_counts_swar(mask);
    let ge2 = ((c >> 1) | (c >> 2)) & 0x1111_1111_1111_1111;
    pack_nibble_bits(ge2) & 0x0FFF
}

/// Dense 13-bit mask of all ranks (`3..=2`) with **exact** card count `2`.
#[inline]
pub const fn exact_pair_ranks13(mask: u64) -> u16 {
    let c = rank_counts_swar(mask);
    let eq2 = ((c >> 1) & !c & !(c >> 2)) & 0x1111_1111_1111_1111;
    pack_nibble_bits(eq2)
}

impl Combo {
    /// Classifies and validates an arbitrary `CardMask` into one of the 6 legal `Combo` classes.
    pub fn from_mask(mask: CardMask) -> Option<Self> {
        let m = mask.0;
        if m == 0 || (m & !FULL_DECK_MASK) != 0 {
            return None;
        }
        let n = m.count_ones() as u8;
        let hc = high_card(m);
        if n == 1 {
            return Some(Self {
                kind: ComboKind::Single,
                mask,
                high_card: hc,
            });
        }

        let lc = low_card(m);
        let min_r = rank_of(lc);
        let max_r = rank_of(hc);

        if min_r == max_r {
            let kind = match n {
                2 => ComboKind::Pair,
                3 => ComboKind::Triple,
                4 => ComboKind::Quad,
                _ => return None,
            };
            return Some(Self {
                kind,
                mask,
                high_card: hc,
            });
        }

        // Straights and ConsecutivePairs cannot include rank 2 (12).
        if max_r == 12 || n < 3 {
            return None;
        }

        let span = max_r - min_r + 1;
        if n == span {
            let p12 = present12(m);
            if p12.count_ones() as u8 == span {
                return Some(Self {
                    kind: ComboKind::Straight(span),
                    mask,
                    high_card: hc,
                });
            }
            return None;
        }

        if (3..=6).contains(&span) && n == 2 * span {
            let eq2 = exact_pair_ranks13(m) & 0x0FFF;
            if eq2.count_ones() as u8 == span {
                return Some(Self {
                    kind: ComboKind::ConsecutivePairs(span),
                    mask,
                    high_card: hc,
                });
            }
        }

        None
    }

    #[inline]
    pub const fn from_packed(pm: PackedMove) -> Option<Self> {
        pm.to_combo()
    }

    #[allow(clippy::len_without_is_empty)]
    #[inline]
    pub const fn len(self) -> u8 {
        self.mask.len()
    }

    #[inline]
    pub const fn is_bomb(self) -> bool {
        matches!(self.kind, ComboKind::Quad | ComboKind::ConsecutivePairs(_))
    }
}

impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for id in self.mask.iter() {
            if !first {
                f.write_str(" ")?;
            }
            first = false;
            f.write_str(card_name(id))?;
        }
        Ok(())
    }
}

impl Action {
    #[inline]
    pub const fn from_packed(pm: PackedMove) -> Self {
        pm.to_action()
    }
}

/// Same-class beat check (`RULES_SPEC.md` §3.2).
#[inline]
pub const fn normal_beats(next: Combo, prev: Combo) -> bool {
    let same_kind = match (next.kind, prev.kind) {
        (ComboKind::Single, ComboKind::Single) => true,
        (ComboKind::Pair, ComboKind::Pair) => true,
        (ComboKind::Triple, ComboKind::Triple) => true,
        (ComboKind::Quad, ComboKind::Quad) => true,
        (ComboKind::Straight(a), ComboKind::Straight(b)) => a == b,
        (ComboKind::ConsecutivePairs(a), ComboKind::ConsecutivePairs(b)) => a == b,
        _ => false,
    };
    same_kind && next.high_card > prev.high_card
}

/// Complete §3.2 + §4.1 Cut Matrix dominance check (`next` over `prev`).
#[inline]
pub const fn beats_or_cuts(next: Combo, prev: Combo) -> bool {
    if normal_beats(next, prev) {
        return true;
    }
    match next.kind {
        ComboKind::ConsecutivePairs(3) => {
            matches!(prev.kind, ComboKind::Single) && rank_of(prev.high_card) == 12
        }
        ComboKind::Quad => match prev.kind {
            ComboKind::Single | ComboKind::Pair => rank_of(prev.high_card) == 12,
            ComboKind::ConsecutivePairs(3) => true,
            _ => false,
        },
        ComboKind::ConsecutivePairs(len) if len >= 4 => match prev.kind {
            ComboKind::Single | ComboKind::Pair => rank_of(prev.high_card) == 12,
            ComboKind::Quad => true,
            ComboKind::ConsecutivePairs(prev_len) => len > prev_len,
            _ => false,
        },
        _ => false,
    }
}

/// Exact Cut ("Chặt") predicate (`RULES_SPEC.md` §4.2).
#[inline]
pub const fn is_cut(next: Combo, prev: Option<Combo>) -> bool {
    prev.is_some() && matches!(next.kind, ComboKind::Quad | ComboKind::ConsecutivePairs(_))
}

/// Returns whether `combo` can be cut by a `ConsecutivePairs(>= 4)`.
#[inline]
pub const fn is_cuttable_by_four_pairs(combo: Combo) -> bool {
    match combo.kind {
        ComboKind::Single | ComboKind::Pair => rank_of(combo.high_card) == 12,
        ComboKind::Quad | ComboKind::ConsecutivePairs(_) => true,
        ComboKind::Triple | ComboKind::Straight(_) => false,
    }
}

/// Exact penalty value of `combo` when cut in-trick (`RULES_SPEC.md` §4.3).
pub const fn cut_value(combo: Combo, penalties: &PenaltyTable) -> i32 {
    match combo.kind {
        ComboKind::Single => {
            if (combo.mask.0 & BLACK_TWOS_MASK) != 0 {
                penalties.black_2
            } else if (combo.mask.0 & RED_TWOS_MASK) != 0 {
                penalties.red_2
            } else {
                0
            }
        }
        ComboKind::Pair => {
            if rank_of(combo.high_card) == 12 {
                let blacks = (combo.mask.0 & BLACK_TWOS_MASK).count_ones() as i32;
                let reds = (combo.mask.0 & RED_TWOS_MASK).count_ones() as i32;
                blacks * penalties.black_2 + reds * penalties.red_2
            } else {
                0
            }
        }
        ComboKind::Quad => penalties.quad,
        ComboKind::ConsecutivePairs(k) => penalties.consecutive_pairs(k),
        ComboKind::Triple | ComboKind::Straight(_) => 0,
    }
}

/// Detects the highest-priority instant-win ("Tới Trắng") condition for a 13-card hand.
pub fn detect_toi_trang(
    hand: CardMask,
    config: &RuleConfig,
    is_first_game: bool,
) -> Option<ToiTrangKind> {
    if !config.enable_toi_trang {
        return None;
    }
    let m = hand.0;
    let p2 = pair_ranks12(m);

    // 1. Six consecutive pairs
    if (p2 & (p2 >> 1) & (p2 >> 2) & (p2 >> 3) & (p2 >> 4) & (p2 >> 5)) != 0 {
        return Some(ToiTrangKind::SixConsecutivePairs);
    }
    // 2. Four 2s
    if (m & TWOS_MASK) == TWOS_MASK {
        return Some(ToiTrangKind::FourTwos);
    }
    // 3. Dragon Straight (3..=A all present)
    if present12(m) == 0x0FFF {
        return Some(ToiTrangKind::DragonStraight);
    }
    // 4. Five consecutive pairs
    if (p2 & (p2 >> 1) & (p2 >> 2) & (p2 >> 3) & (p2 >> 4)) != 0 {
        return Some(ToiTrangKind::FiveConsecutivePairs);
    }
    // 5. Six pairs (any ranks, Quad = 2 pairs, Triple = 1 pair)
    let c = rank_counts_swar(m);
    let pairs_2_or_3 = ((c >> 1) & 0x1111_1111_1111_1111).count_ones();
    let quads = ((c >> 2) & 0x1111_1111_1111_1111).count_ones();
    if pairs_2_or_3 + 2 * quads >= 6 {
        return Some(ToiTrangKind::SixPairs);
    }
    // 6. Optional: Four 3s on first game
    if config.toi_trang_quad_3_first_game && is_first_game && (m & 0xF) == 0xF {
        return Some(ToiTrangKind::FourThreesFirstGame);
    }
    // 7. Optional: All 13 cards same color
    if config.toi_trang_same_color
        && m != 0
        && ((m & RED_CARDS_MASK) == m || (m & BLACK_CARDS_MASK) == m)
    {
        return Some(ToiTrangKind::SameColor);
    }

    None
}

/// Exact card-disjoint maximum Thối penalty (`2`s + non-overlapping Bombs over `3..=A`).
pub fn thoi_penalty(hand: CardMask, penalties: &PenaltyTable) -> i32 {
    let m = hand.0;
    let twos = ((m & BLACK_TWOS_MASK).count_ones() as i32) * penalties.black_2
        + ((m & RED_TWOS_MASK).count_ones() as i32) * penalties.red_2;

    let non_twos = m & NON_TWOS_MASK;
    if non_twos == 0 {
        return twos;
    }

    let c = rank_counts_swar(non_twos);
    let mut counts = [0u8; 12];
    let mut r = 0usize;
    while r < 12 {
        counts[r] = ((c >> (r * 4)) & 0xF) as u8;
        r += 1;
    }

    twos + best_disjoint_bombs(&mut counts, 0, penalties)
}

fn best_disjoint_bombs(counts: &mut [u8; 12], r: usize, penalties: &PenaltyTable) -> i32 {
    let mut cur = r;
    while cur < 12 && counts[cur] < 2 {
        cur += 1;
    }
    if cur >= 12 {
        return 0;
    }

    // Option A: skip this rank (use at most 0 bombs starting here)
    let mut best = best_disjoint_bombs(counts, cur + 1, penalties);

    // Option B: consume Quad at `cur`
    if counts[cur] == 4 {
        counts[cur] = 0;
        let cand = penalties.quad + best_disjoint_bombs(counts, cur + 1, penalties);
        counts[cur] = 4;
        if cand > best {
            best = cand;
        }
    }

    // Option C: consume ConsecutivePairs(k in 3..=6) starting at `cur`
    let mut k = 3usize;
    while k <= 6 && cur + k <= 12 {
        let mut ok = true;
        let mut idx = cur;
        while idx < cur + k {
            if counts[idx] < 2 {
                ok = false;
                break;
            }
            idx += 1;
        }
        if !ok {
            break;
        }
        let mut idx = cur;
        while idx < cur + k {
            counts[idx] -= 2;
            idx += 1;
        }
        let next_r = if counts[cur] >= 2 { cur } else { cur + 1 };
        let cand = penalties.consecutive_pairs(k as u8)
            + best_disjoint_bombs(counts, next_r, penalties);
        let mut idx = cur;
        while idx < cur + k {
            counts[idx] += 2;
            idx += 1;
        }
        if cand > best {
            best = cand;
        }
        k += 1;
    }

    best
}

/// Parameters controlling move generation in `generate_legal_moves_into`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoveGenContext {
    pub hand: CardMask,
    pub prev_combo: Option<Combo>,
    pub must_include_3_spades: bool,
    pub forbid_ending_with_2: bool,
    pub allow_pass_when_stuck: bool,
    pub is_cut_window_only: bool,
    pub bypass_pass_lock_4_pairs_only: bool,
}

/// Generates all legal `PackedMove`s directly into `out` with zero heap allocations.
pub fn generate_legal_moves_into(ctx: &MoveGenContext, out: &mut MoveList) {
    out.clear();
    let hand_u64 = ctx.hand.0;
    if hand_u64 == 0 {
        return;
    }

    if ctx.is_cut_window_only {
        if let Some(prev) = ctx.prev_combo {
            emit_cutting_four_plus_pairs(ctx.hand, prev, out);
            out.push(PackedMove::DECLINE_CUT_WINDOW);
        }
        return;
    }

    if ctx.bypass_pass_lock_4_pairs_only {
        if let Some(prev) = ctx.prev_combo {
            emit_cutting_four_plus_pairs(ctx.hand, prev, out);
        }
        return;
    }

    match ctx.prev_combo {
        None => {
            // Free lead
            let must_3s = ctx.must_include_3_spades;
            let forbid_2 = ctx.forbid_ending_with_2;

            // 1. Singles
            if must_3s {
                if (hand_u64 & THREE_SPADES_BIT) != 0 {
                    out.push(PackedMove::pack_combo(ComboKind::Single, THREE_SPADES_BIT, 0));
                }
            } else {
                let mut m = hand_u64;
                while m != 0 {
                    let id = m.trailing_zeros() as u8;
                    m &= m - 1;
                    let bit = 1u64 << id;
                    if forbid_2 && bit == hand_u64 && rank_of(id) == 12 {
                        continue;
                    }
                    out.push(PackedMove::pack_combo(ComboKind::Single, bit, id));
                }
            }

            // 2. Pairs, Triples, Quads via SWAR rank counts + LUTs
            let counts = rank_counts_swar(hand_u64);
            let r_end = if must_3s { 1 } else { 13 };
            let mut r = 0u8;
            while r < r_end {
                let cnt = ((counts >> (r * 4)) & 0xF) as u8;
                if cnt >= 2 {
                    let nib = ((hand_u64 >> (r * 4)) & 0xF) as usize;
                    let pair_entry = &PAIR_LUT[nib];
                    let mut i = 0usize;
                    while i < pair_entry.len as usize {
                        let (sub, max_suit) = pair_entry.entries[i];
                        if !must_3s || (sub & 1) != 0 {
                            let mask = (sub as u64) << (r * 4);
                            if !(forbid_2 && r == 12 && mask == hand_u64) {
                                out.push(PackedMove::pack_combo(
                                    ComboKind::Pair,
                                    mask,
                                    r * 4 + max_suit,
                                ));
                            }
                        }
                        i += 1;
                    }
                    if cnt >= 3 {
                        let triple_entry = &TRIPLE_LUT[nib];
                        let mut i = 0usize;
                        while i < triple_entry.len as usize {
                            let (sub, max_suit) = triple_entry.entries[i];
                            if !must_3s || (sub & 1) != 0 {
                                let mask = (sub as u64) << (r * 4);
                                if !(forbid_2 && r == 12 && mask == hand_u64) {
                                    out.push(PackedMove::pack_combo(
                                        ComboKind::Triple,
                                        mask,
                                        r * 4 + max_suit,
                                    ));
                                }
                            }
                            i += 1;
                        }
                        if cnt == 4 {
                            let mask = 0xFu64 << (r * 4);
                            if !(forbid_2 && r == 12 && mask == hand_u64) {
                                out.push(PackedMove::pack_combo(ComboKind::Quad, mask, r * 4 + 3));
                            }
                        }
                    }
                }
                r += 1;
            }

            // 3. Straights & ConsecutivePairs (never include rank 2)
            emit_straights(ctx.hand, 3, 12, None, must_3s, out);
            emit_consec_pairs(ctx.hand, 3, 6, None, must_3s, out);

            // Stuck-on-2s Free-Lead Escape (RULES_SPEC.md §5.3)
            if out.is_empty() && ctx.allow_pass_when_stuck {
                out.push(PackedMove::PASS);
            }
        }
        Some(prev) => {
            let forbid_2 = ctx.forbid_ending_with_2;
            match prev.kind {
                ComboKind::Single => {
                    // Higher singles
                    let shift = prev.high_card + 1;
                    if shift < 52 {
                        let mut m = hand_u64 & !((1u64 << shift) - 1);
                        while m != 0 {
                            let id = m.trailing_zeros() as u8;
                            m &= m - 1;
                            let bit = 1u64 << id;
                            if forbid_2 && bit == hand_u64 && rank_of(id) == 12 {
                                continue;
                            }
                            out.push(PackedMove::pack_combo(ComboKind::Single, bit, id));
                        }
                    }
                    // Cuts on Single(2)
                    if rank_of(prev.high_card) == 12 {
                        emit_consec_pairs(ctx.hand, 3, 6, None, false, out);
                        emit_quads_above(ctx.hand, None, forbid_2, out);
                    }
                }
                ComboKind::Pair => {
                    let prev_r = rank_of(prev.high_card);
                    let prev_suit = suit_of(prev.high_card);
                    let counts = rank_counts_swar(hand_u64);
                    let mut r = prev_r;
                    while r < 13 {
                        let cnt = ((counts >> (r * 4)) & 0xF) as u8;
                        if cnt >= 2 {
                            let nib = ((hand_u64 >> (r * 4)) & 0xF) as usize;
                            let pair_entry = &PAIR_LUT[nib];
                            let mut i = 0usize;
                            while i < pair_entry.len as usize {
                                let (sub, max_suit) = pair_entry.entries[i];
                                if r > prev_r || max_suit > prev_suit {
                                    let mask = (sub as u64) << (r * 4);
                                    if !(forbid_2 && r == 12 && mask == hand_u64) {
                                        out.push(PackedMove::pack_combo(
                                            ComboKind::Pair,
                                            mask,
                                            r * 4 + max_suit,
                                        ));
                                    }
                                }
                                i += 1;
                            }
                        }
                        r += 1;
                    }
                    // Cuts on Pair(2)
                    if prev_r == 12 {
                        emit_quads_above(ctx.hand, None, forbid_2, out);
                        emit_consec_pairs(ctx.hand, 4, 6, None, false, out);
                    }
                }
                ComboKind::Triple => {
                    let prev_r = rank_of(prev.high_card);
                    let prev_suit = suit_of(prev.high_card);
                    let counts = rank_counts_swar(hand_u64);
                    let mut r = prev_r;
                    while r < 13 {
                        let cnt = ((counts >> (r * 4)) & 0xF) as u8;
                        if cnt >= 3 {
                            let nib = ((hand_u64 >> (r * 4)) & 0xF) as usize;
                            let triple_entry = &TRIPLE_LUT[nib];
                            let mut i = 0usize;
                            while i < triple_entry.len as usize {
                                let (sub, max_suit) = triple_entry.entries[i];
                                if r > prev_r || max_suit > prev_suit {
                                    let mask = (sub as u64) << (r * 4);
                                    if !(forbid_2 && r == 12 && mask == hand_u64) {
                                        out.push(PackedMove::pack_combo(
                                            ComboKind::Triple,
                                            mask,
                                            r * 4 + max_suit,
                                        ));
                                    }
                                }
                                i += 1;
                            }
                        }
                        r += 1;
                    }
                }
                ComboKind::Quad => {
                    let prev_r = rank_of(prev.high_card);
                    emit_quads_above(ctx.hand, Some(prev_r), forbid_2, out);
                    emit_consec_pairs(ctx.hand, 4, 6, None, false, out);
                }
                ComboKind::Straight(len) => {
                    emit_straights(ctx.hand, len, len, Some(prev.high_card), false, out);
                }
                ComboKind::ConsecutivePairs(k) => {
                    emit_consec_pairs(ctx.hand, k, k, Some(prev.high_card), false, out);
                    if k == 3 {
                        emit_quads_above(ctx.hand, None, forbid_2, out);
                        emit_consec_pairs(ctx.hand, 4, 6, None, false, out);
                    } else if k < 6 {
                        emit_consec_pairs(ctx.hand, k + 1, 6, None, false, out);
                    }
                }
            }
            out.push(PackedMove::PASS);
        }
    }
}

/// Convenience allocation wrapper returning `Vec<Action>`.
pub fn generate_legal_moves(ctx: &MoveGenContext) -> Vec<Action> {
    let mut list = MoveList::new();
    generate_legal_moves_into(ctx, &mut list);
    list.as_slice().iter().map(|pm| pm.to_action()).collect()
}

/// Fast predicate checking whether `hand` holds at least one `ConsecutivePairs(>= 4)` cutting `prev`.
pub fn has_cutting_four_plus_pairs(hand: CardMask, prev: Combo) -> bool {
    if !is_cuttable_by_four_pairs(prev) {
        return false;
    }
    let p2 = pair_ranks12(hand.0);
    // Any 4-consecutive-pairs exists iff p2 has >= 4 contiguous bits.
    if (p2 & (p2 >> 1) & (p2 >> 2) & (p2 >> 3)) == 0 {
        return false;
    }
    let mut list = MoveList::new();
    emit_cutting_four_plus_pairs(hand, prev, &mut list);
    !list.is_empty()
}

fn emit_cutting_four_plus_pairs(hand: CardMask, prev: Combo, out: &mut MoveList) {
    match prev.kind {
        ComboKind::Single | ComboKind::Pair if rank_of(prev.high_card) == 12 => {
            emit_consec_pairs(hand, 4, 6, None, false, out);
        }
        ComboKind::Quad | ComboKind::ConsecutivePairs(3) => {
            emit_consec_pairs(hand, 4, 6, None, false, out);
        }
        ComboKind::ConsecutivePairs(k) if k >= 4 => {
            emit_consec_pairs(hand, k, k, Some(prev.high_card), false, out);
            if k < 6 {
                emit_consec_pairs(hand, k + 1, 6, None, false, out);
            }
        }
        _ => {}
    }
}

fn emit_quads_above(
    hand: CardMask,
    min_rank_exclusive: Option<u8>,
    forbid_2: bool,
    out: &mut MoveList,
) {
    let hand_u64 = hand.0;
    let counts = rank_counts_swar(hand_u64);
    let start_r = match min_rank_exclusive {
        Some(r) => r + 1,
        None => 0,
    };
    let mut r = start_r;
    while r < 13 {
        if ((counts >> (r * 4)) & 0xF) == 4 {
            let mask = 0xFu64 << (r * 4);
            if !(forbid_2 && r == 12 && mask == hand_u64) {
                out.push(PackedMove::pack_combo(ComboKind::Quad, mask, r * 4 + 3));
            }
        }
        r += 1;
    }
}

fn emit_straights(
    hand: CardMask,
    min_len: u8,
    max_len: u8,
    min_hc_exclusive: Option<u8>,
    must_3s: bool,
    out: &mut MoveList,
) {
    let p12 = present12(hand.0);
    let s_max = if must_3s { 0 } else { 12 - min_len };
    let mut s = 0u8;
    while s <= s_max {
        let run = (!(p12 >> s)).trailing_zeros() as u8;
        if run >= min_len {
            let hi_len = if run < max_len { run } else { max_len };
            let mut len = min_len;
            while len <= hi_len {
                let top_rank = s + len - 1;
                let min_top_suit = match min_hc_exclusive {
                    Some(prev_hc) => {
                        let pr = rank_of(prev_hc);
                        if top_rank < pr {
                            len += 1;
                            continue;
                        } else if top_rank == pr {
                            suit_of(prev_hc) + 1
                        } else {
                            0
                        }
                    }
                    None => 0,
                };
                if min_top_suit < 4 {
                    let mut nibs = [0u8; 12];
                    let mut ok = true;
                    let mut i = 0u8;
                    while i < len {
                        let r = s + i;
                        let mut nib = ((hand.0 >> (r * 4)) & 0xF) as u8;
                        if must_3s && r == 0 {
                            nib &= 1;
                        }
                        if r == top_rank {
                            nib &= (0xFu8 << min_top_suit) & 0xF;
                        }
                        if nib == 0 {
                            ok = false;
                            break;
                        }
                        nibs[i as usize] = nib;
                        i += 1;
                    }
                    if ok {
                        dfs_straight(&nibs[..len as usize], s, len, 0, 0, out);
                    }
                }
                len += 1;
            }
        }
        s += 1;
    }
}

fn dfs_straight(
    nibs: &[u8],
    start_rank: u8,
    len: u8,
    idx: usize,
    acc_mask: u64,
    out: &mut MoveList,
) {
    let mut nib = nibs[idx];
    let r = start_rank + (idx as u8);
    if idx + 1 == len as usize {
        while nib != 0 {
            let suit = nib.trailing_zeros() as u8;
            nib &= nib - 1;
            let mask = acc_mask | (1u64 << (r * 4 + suit));
            out.push(PackedMove::pack_combo(
                ComboKind::Straight(len),
                mask,
                r * 4 + suit,
            ));
        }
    } else {
        while nib != 0 {
            let suit = nib.trailing_zeros() as u8;
            nib &= nib - 1;
            let next_mask = acc_mask | (1u64 << (r * 4 + suit));
            dfs_straight(nibs, start_rank, len, idx + 1, next_mask, out);
        }
    }
}

fn emit_consec_pairs(
    hand: CardMask,
    min_k: u8,
    max_k: u8,
    min_hc_exclusive: Option<u8>,
    must_3s: bool,
    out: &mut MoveList,
) {
    let p2 = pair_ranks12(hand.0);
    let s_max = if must_3s { 0 } else { 12 - min_k };
    let mut s = 0u8;
    while s <= s_max {
        let run = (!(p2 >> s)).trailing_zeros() as u8;
        if run >= min_k {
            let hi_k = if run < max_k { run } else { max_k };
            let mut k = min_k;
            while k <= hi_k {
                let top_rank = s + k - 1;
                let min_top_suit = match min_hc_exclusive {
                    Some(prev_hc) => {
                        let pr = rank_of(prev_hc);
                        if top_rank < pr {
                            k += 1;
                            continue;
                        } else if top_rank == pr {
                            suit_of(prev_hc) + 1
                        } else {
                            0
                        }
                    }
                    None => 0,
                };
                if min_top_suit < 4 {
                    let mut nibs = [0usize; 6];
                    let mut ok = true;
                    let mut i = 0u8;
                    while i < k {
                        let r = s + i;
                        let nib = ((hand.0 >> (r * 4)) & 0xF) as usize;
                        if r == top_rank {
                            let entry = &PAIR_LUT[nib];
                            let mut any = false;
                            let mut j = 0usize;
                            while j < entry.len as usize {
                                if entry.entries[j].1 >= min_top_suit {
                                    any = true;
                                    break;
                                }
                                j += 1;
                            }
                            if !any {
                                ok = false;
                                break;
                            }
                        }
                        nibs[i as usize] = nib;
                        i += 1;
                    }
                    if ok {
                        dfs_consec_pairs(
                            &nibs[..k as usize],
                            s,
                            k,
                            must_3s,
                            min_top_suit,
                            0,
                            0,
                            out,
                        );
                    }
                }
                k += 1;
            }
        }
        s += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn dfs_consec_pairs(
    nibs: &[usize],
    start_rank: u8,
    k: u8,
    must_3s: bool,
    min_top_suit: u8,
    idx: usize,
    acc_mask: u64,
    out: &mut MoveList,
) {
    let r = start_rank + (idx as u8);
    let entry = &PAIR_LUT[nibs[idx]];
    let is_last = idx + 1 == k as usize;
    let mut i = 0usize;
    while i < entry.len as usize {
        let (sub, max_suit) = entry.entries[i];
        i += 1;
        if must_3s && r == 0 && (sub & 1) == 0 {
            continue;
        }
        if is_last && max_suit < min_top_suit {
            continue;
        }
        let next_mask = acc_mask | ((sub as u64) << (r * 4));
        if is_last {
            out.push(PackedMove::pack_combo(
                ComboKind::ConsecutivePairs(k),
                next_mask,
                r * 4 + max_suit,
            ));
        } else {
            dfs_consec_pairs(
                nibs,
                start_rank,
                k,
                must_3s,
                min_top_suit,
                idx + 1,
                next_mask,
                out,
            );
        }
    }
}
