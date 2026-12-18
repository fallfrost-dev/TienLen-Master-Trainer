use core::fmt;
use core::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Not};

/// Number of cards in a standard Tiến Lên deck.
pub const DECK_LEN: usize = 52;

/// Bitmask containing all 52 valid card bits (`0..=51`).
pub const FULL_DECK_MASK: u64 = (1u64 << 52) - 1;

/// Bit corresponding to `3♠` (`card_id = 0`).
pub const THREE_SPADES_BIT: u64 = 1u64 << 0;

/// Bitmask containing all four `2`s (`48..=51`).
pub const TWOS_MASK: u64 = 0b1111u64 << (12 * 4);

/// Bitmask containing the black `2`s (`2♠ = 48`, `2♣ = 49`).
pub const BLACK_TWOS_MASK: u64 = (1u64 << 48) | (1u64 << 49);

/// Bitmask containing the red `2`s (`2♦ = 50`, `2♥ = 51`).
pub const RED_TWOS_MASK: u64 = (1u64 << 50) | (1u64 << 51);

/// Bitmask containing all non-`2` cards (`3..=A`, `0..=47`).
pub const NON_TWOS_MASK: u64 = FULL_DECK_MASK & !TWOS_MASK;

/// Bitmask of all red cards (`♦` and `♥`, suits `2` and `3`).
pub const RED_CARDS_MASK: u64 = 0x000C_CCCC_CCCC_CCCC;

/// Bitmask of all black cards (`♠` and `♣`, suits `0` and `1`).
pub const BLACK_CARDS_MASK: u64 = 0x0003_3333_3333_3333;

const CARD_NAMES: [&str; DECK_LEN] = [
    "3♠", "3♣", "3♦", "3♥",
    "4♠", "4♣", "4♦", "4♥",
    "5♠", "5♣", "5♦", "5♥",
    "6♠", "6♣", "6♦", "6♥",
    "7♠", "7♣", "7♦", "7♥",
    "8♠", "8♣", "8♦", "8♥",
    "9♠", "9♣", "9♦", "9♥",
    "10♠", "10♣", "10♦", "10♥",
    "J♠", "J♣", "J♦", "J♥",
    "Q♠", "Q♣", "Q♦", "Q♥",
    "K♠", "K♣", "K♦", "K♥",
    "A♠", "A♣", "A♦", "A♥",
    "2♠", "2♣", "2♦", "2♥",
];

/// Seat identifier in `{0, 1, 2, 3}` rotating clockwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlayerId(pub u8);

impl PlayerId {
    pub const ALL: [PlayerId; 4] = [PlayerId(0), PlayerId(1), PlayerId(2), PlayerId(3)];

    #[inline]
    pub const fn new(id: u8) -> Self {
        Self(id & 3)
    }

    #[inline]
    pub const fn index(self) -> usize {
        (self.0 & 3) as usize
    }

    #[inline]
    pub const fn next(self) -> Self {
        Self((self.0 + 1) & 3)
    }

    #[inline]
    pub const fn bit(self) -> u8 {
        1u8 << (self.0 & 3)
    }

    /// Clockwise seat distance from `start` (`0..=3`).
    #[inline]
    pub const fn distance_from(self, start: Self) -> u8 {
        ((self.0 & 3) + 4 - (start.0 & 3)) & 3
    }
}

impl fmt::Display for PlayerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "P{}", self.0)
    }
}

/// Compact 52-card set stored in bits `0..=51` of a `u64`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CardMask(pub u64);

impl CardMask {
    pub const EMPTY: Self = Self(0);
    pub const FULL: Self = Self(FULL_DECK_MASK);

    #[inline]
    pub const fn new(bits: u64) -> Self {
        Self(bits & FULL_DECK_MASK)
    }

    #[inline]
    pub const fn from_card(id: u8) -> Self {
        debug_assert!(id < DECK_LEN as u8);
        Self(1u64 << id)
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[inline]
    pub const fn len(self) -> u8 {
        self.0.count_ones() as u8
    }

    #[inline]
    pub const fn contains(self, id: u8) -> bool {
        id < DECK_LEN as u8 && (self.0 & (1u64 << id)) != 0
    }

    #[inline]
    pub const fn contains_mask(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[inline]
    pub fn insert(&mut self, id: u8) {
        debug_assert!(id < DECK_LEN as u8);
        self.0 |= 1u64 << id;
    }

    #[inline]
    pub fn remove(&mut self, id: u8) {
        debug_assert!(id < DECK_LEN as u8);
        self.0 &= !(1u64 << id);
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline]
    pub const fn intersect(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    #[inline]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Highest `card_id` in this non-empty mask.
    #[inline]
    pub const fn high_card(self) -> u8 {
        high_card(self.0)
    }

    /// Lowest `card_id` in this non-empty mask.
    #[inline]
    pub const fn low_card(self) -> u8 {
        low_card(self.0)
    }

    /// Iterates card IDs from weakest (`3♠`) to strongest (`2♥`).
    #[inline]
    pub const fn iter(self) -> CardIter {
        CardIter(self.0)
    }
}

impl BitOr for CardMask {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for CardMask {
    #[inline]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for CardMask {
    type Output = Self;
    #[inline]
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for CardMask {
    #[inline]
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl BitXor for CardMask {
    type Output = Self;
    #[inline]
    fn bitxor(self, rhs: Self) -> Self {
        Self(self.0 ^ rhs.0)
    }
}

impl BitXorAssign for CardMask {
    #[inline]
    fn bitxor_assign(&mut self, rhs: Self) {
        self.0 ^= rhs.0;
    }
}

impl Not for CardMask {
    type Output = Self;
    #[inline]
    fn not(self) -> Self {
        Self(FULL_DECK_MASK & !self.0)
    }
}

impl fmt::Display for CardMask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[")?;
        let mut first = true;
        for id in self.iter() {
            if !first {
                f.write_str(" ")?;
            }
            first = false;
            f.write_str(card_name(id))?;
        }
        f.write_str("]")
    }
}

/// Ascending iterator over card IDs set in a `CardMask`.
#[derive(Clone, Copy, Debug)]
pub struct CardIter(u64);

impl Iterator for CardIter {
    type Item = u8;

    #[inline]
    fn next(&mut self) -> Option<u8> {
        if self.0 == 0 {
            None
        } else {
            let id = self.0.trailing_zeros() as u8;
            self.0 &= self.0 - 1;
            Some(id)
        }
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.0.count_ones() as usize;
        (len, Some(len))
    }
}

impl ExactSizeIterator for CardIter {}

/// Computes `card_id = rank * 4 + suit` (`rank` in `0..=12`, `suit` in `0..=3`).
#[inline]
pub const fn card_id(rank: u8, suit: u8) -> u8 {
    debug_assert!(rank < 13 && suit < 4);
    (rank << 2) | suit
}

/// Extracts `rank` in `0..=12` (`0 = 3`, ..., `11 = A`, `12 = 2`).
#[inline]
pub const fn rank_of(card_id: u8) -> u8 {
    card_id >> 2
}

/// Extracts `suit` in `0..=3` (`0 = ♠`, `1 = ♣`, `2 = ♦`, `3 = ♥`).
#[inline]
pub const fn suit_of(card_id: u8) -> u8 {
    card_id & 0b11
}

/// 4-bit mask covering all suits of `rank` (`0..=12`).
#[inline]
pub const fn rank_mask(rank: u8) -> u64 {
    0b1111u64 << (rank * 4)
}

/// Single-bit mask for `card_id` (`0..52`).
#[inline]
pub const fn card_bit(card_id: u8) -> u64 {
    1u64 << card_id
}

/// Highest `card_id` in non-empty bitmask `mask`.
#[inline]
pub const fn high_card(mask: u64) -> u8 {
    debug_assert!(mask != 0);
    (63 - mask.leading_zeros()) as u8
}

/// Lowest `card_id` in non-empty bitmask `mask`.
#[inline]
pub const fn low_card(mask: u64) -> u8 {
    debug_assert!(mask != 0);
    mask.trailing_zeros() as u8
}

/// Returns static card face string (`"3♠"`..`"2♥"`).
#[inline]
pub fn card_name(card_id: u8) -> &'static str {
    CARD_NAMES
        .get(card_id as usize)
        .copied()
        .unwrap_or("??")
}

/// Parses a card string (`"3♠"`/`"3S"`, `"10♥"`/`"TH"`, `"2♦"`/`"2D"`).
pub fn parse_card_name(s: &str) -> Option<u8> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut chars = trimmed.chars();
    let suit_ch = chars.next_back()?;
    let rank_str = chars.as_str();
    let suit = match suit_ch {
        '♠' | 'S' | 's' => 0,
        '♣' | 'C' | 'c' => 1,
        '♦' | 'D' | 'd' => 2,
        '♥' | 'H' | 'h' => 3,
        _ => return None,
    };
    let rank = match rank_str {
        "3" => 0,
        "4" => 1,
        "5" => 2,
        "6" => 3,
        "7" => 4,
        "8" => 5,
        "9" => 6,
        "10" | "T" | "t" => 7,
        "J" | "j" => 8,
        "Q" | "q" => 9,
        "K" | "k" => 10,
        "A" | "a" => 11,
        "2" => 12,
        _ => return None,
    };
    Some(card_id(rank, suit))
}

/// Deterministic SplitMix64 generator used to expand 64-bit seeds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    #[inline]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

/// Fast, deterministic Xoshiro256++ PRNG for shuffling & AI sampling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Xoshiro256PlusPlus {
    s: [u64; 4],
}

impl Xoshiro256PlusPlus {
    pub fn from_seed(seed: u64) -> Self {
        let mut sm = SplitMix64::new(seed);
        let s = [sm.next_u64(), sm.next_u64(), sm.next_u64(), sm.next_u64()];
        Self { s }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        let result = self.s[0]
            .wrapping_add(self.s[3])
            .rotate_left(23)
            .wrapping_add(self.s[0]);
        let t = self.s[1] << 17;

        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// Unbiased uniform integer in `0..bound` (Lemire's fast nearly-divisionless method).
    #[inline]
    pub fn gen_range_usize(&mut self, bound: usize) -> usize {
        debug_assert!(bound > 0);
        let range = bound as u64;
        let mut x = self.next_u64();
        let mut m = (x as u128) * (range as u128);
        let mut l = m as u64;
        if l < range {
            let t = range.wrapping_neg() % range;
            while l < t {
                x = self.next_u64();
                m = (x as u128) * (range as u128);
                l = m as u64;
            }
        }
        (m >> 64) as usize
    }
}

/// Deterministically shuffles and deals 4 hands of 13 cards from `seed`.
pub fn deal_hands(seed: u64) -> [CardMask; 4] {
    let mut deck = [0u8; DECK_LEN];
    let mut i = 0usize;
    while i < DECK_LEN {
        deck[i] = i as u8;
        i += 1;
    }

    let mut rng = Xoshiro256PlusPlus::from_seed(seed);
    let mut idx = DECK_LEN - 1;
    while idx > 0 {
        let j = rng.gen_range_usize(idx + 1);
        deck.swap(idx, j);
        idx -= 1;
    }

    let mut hands = [CardMask::EMPTY; 4];
    for (p, slot) in hands.iter_mut().enumerate() {
        let mut mask = 0u64;
        let base = p * 13;
        for k in 0..13 {
            mask |= 1u64 << deck[base + k];
        }
        *slot = CardMask(mask);
    }
    hands
}
