#![forbid(unsafe_code)]

//! Zero-dependency competitive Tiến Lên Miền Nam game engine.
//!
//! Conforms strictly to `docs/RULES_SPEC.md` and enforces the anti-cheat
//! `AiView` / `PublicObservation` boundary at compile time.

pub mod cards;
pub mod combo;
pub mod engine;
pub mod rules;

pub use cards::{
    card_bit, card_id, card_name, deal_hands, high_card, low_card, parse_card_name, rank_mask,
    rank_of, suit_of, CardIter, CardMask, PlayerId, SplitMix64, Xoshiro256PlusPlus,
    BLACK_CARDS_MASK, BLACK_TWOS_MASK, DECK_LEN, FULL_DECK_MASK, NON_TWOS_MASK, RED_CARDS_MASK,
    RED_TWOS_MASK, THREE_SPADES_BIT, TWOS_MASK,
};
pub use combo::{
    beats_or_cuts, cut_value, detect_toi_trang, exact_pair_ranks13, generate_legal_moves,
    generate_legal_moves_into, has_cutting_four_plus_pairs, is_cut, is_cuttable_by_four_pairs,
    normal_beats, pack_nibble_bits, pair_ranks12, present12, present_ranks13, rank_counts_swar,
    thoi_penalty, Action, Combo, ComboKind, MoveGenContext, MoveList, PackedMove, PairSubmasks,
    ToiTrangKind, TripleSubmasks, MAX_MOVES, PAIR_LUT, TAG_CONSEC_PAIRS, TAG_DECLINE_CUT,
    TAG_PAIR, TAG_PASS, TAG_QUAD, TAG_SINGLE, TAG_STRAIGHT, TAG_TRIPLE, TRIPLE_LUT,
};
pub use engine::{
    legal_actions_from_view, legal_moves_into_from_view, AiAgent, AiView, GameState, MoveError,
    PendingCut, PublicEvent, PublicObservation, PublicPhase, PublicTrickState,
};
pub use rules::{GameMode, PenaltyTable, RuleConfig};
