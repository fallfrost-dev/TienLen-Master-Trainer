//! Strategic questions use only the player's hand, public plays and public hand sizes.
use crate::{MemoryLedger, ProbeAnswer as A, ProbePayload as Q};
use tienlen_core::{
    beats_or_cuts, generate_legal_moves, rank_mask, Action, CardMask, Combo, ComboKind,
    MoveGenContext, PlayerId, PublicObservation, TWOS_MASK,
};

// For each shape and ending rank only its strongest available high card matters.
// Never run the 13-card move generator on a pooled set of up to 39 cards.
fn can_beat(l: &MemoryLedger, target: Combo, forbid_last_two: bool) -> bool {
    let capacity = l.max_opponent_hand_count();
    let possible = |start: u8, length: u8, copies: u8| {
        let size = length * copies;
        if size > capacity {
            return false;
        }
        let mut mask = 0u64;
        for rank in start..start + length {
            let mut available = l.unseen_mask.0 & rank_mask(rank);
            for _ in 0..copies {
                if available == 0 {
                    return false;
                }
                let bit = 1u64 << (63 - available.leading_zeros());
                mask |= bit;
                available ^= bit;
            }
        }
        if forbid_last_two && capacity == size && mask & TWOS_MASK != 0 {
            return false;
        }
        Combo::from_mask(CardMask(mask)).is_some_and(|c| beats_or_cuts(c, target))
    };
    let (width, copies) = match target.kind {
        ComboKind::Single => (1, 1),
        ComboKind::Pair => (1, 2),
        ComboKind::Triple => (1, 3),
        ComboKind::Straight(n) => (n, 1),
        _ => return false,
    };
    let end = if width == 1 { 13 } else { 12 };
    if (0..=end - width).any(|start| possible(start, width, copies)) {
        return true;
    }
    // Core decides which bombs can cut this particular lead.
    (0..13).any(|r| possible(r, 1, 4)) || (3..=4).any(|n| (0..=12 - n).any(|r| possible(r, n, 2)))
}

// Uniform assignment to the remaining opponent slots. Count the complement
// (all copies fall into distinct hands) using elementary symmetric sums.
fn likely_pair(sizes: &[u8], copies: u8) -> bool {
    let mut distinct = [1u32, 0, 0, 0, 0];
    let mut total = 0u32;
    for &size in sizes {
        total += size as u32;
        for i in (1..=copies as usize).rev() {
            distinct[i] += distinct[i - 1] * size as u32;
        }
    }
    let mut ways = 1;
    for i in 0..copies as u32 {
        ways = ways * (total - i) / (i + 1);
    }
    ways > 2 * distinct[copies as usize]
}

pub(crate) fn questions(
    l: &MemoryLedger,
    public: &PublicObservation,
    level: u8,
    mut add: impl FnMut(Q, A, f32),
) {
    let mut sizes = Vec::new();
    for seat in PlayerId::ALL {
        let count = l.hand_counts[seat.index()];
        if seat != l.human_seat && count > 0 {
            sizes.push(count);
            if count < 13 {
                add(Q::OpponentCardCount { seat }, A::Count(count), 1.0);
            }
        }
    }
    let low = match level {
        1 => 12,
        2 => 9,
        _ => 6,
    };
    for rank in low..13 {
        let n = l.unseen_rank_count(rank);
        if rank == 12 || l.rank_has_played_card(rank) {
            add(
                Q::UnseenRankCount { rank },
                A::Count(n),
                if rank == 12 { 5.0 } else { 1.4 },
            );
        }
        if level == 5 && sizes.len() >= 2 && n <= sizes.iter().sum() && l.rank_has_played_card(rank)
        {
            add(Q::PairOdds { rank }, A::Bool(likely_pair(&sizes, n)), 3.0);
        }
    }
    if level >= 2 && !l.my_hand.is_empty() {
        let forbid = public.config.forbid_ending_with_2;
        let moves = generate_legal_moves(&MoveGenContext {
            hand: l.my_hand,
            prev_combo: None,
            must_include_3_spades: false,
            forbid_ending_with_2: forbid,
            allow_pass_when_stuck: false,
            is_cut_window_only: false,
            bypass_pass_lock_4_pairs_only: false,
        });
        // Keep one high example per family so long runs do not flood the draw.
        let mut best: [Option<Combo>; 4] = [None; 4];
        for action in moves {
            let Action::Play(c) = action else { continue };
            let slot = match c.kind {
                ComboKind::Single => 0,
                ComboKind::Pair if level >= 3 => 1,
                ComboKind::Triple if level >= 3 => 2,
                ComboKind::Straight(_) if level >= 4 => 3,
                _ => continue,
            };
            if best[slot].map_or(true, |b| (c.high_card, c.len()) > (b.high_card, b.len())) {
                best[slot] = Some(c);
            }
        }
        for target in best.into_iter().flatten() {
            add(
                Q::CanBeat { target },
                A::Bool(can_beat(l, target, forbid)),
                4.0,
            );
        }
    }
    if level >= 4 {
        for rank in 0..13 {
            add(
                Q::DeadCardQuad { rank },
                A::Bool(l.can_opponents_hold_quad(rank)),
                0.25,
            );
        }
        for num_pairs in 3..=4 {
            for start_rank in 0..=12 - num_pairs {
                add(
                    Q::DeadCardConsecutivePairs {
                        start_rank,
                        num_pairs,
                    },
                    A::Bool(l.can_opponents_hold_consecutive_pairs(start_rank, num_pairs)),
                    0.35,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(ids: &[u8]) -> Combo {
        Combo::from_mask(CardMask(ids.iter().fold(0, |m, id| m | 1u64 << id))).unwrap()
    }

    #[test]
    fn threats_match_core_for_single_pair_triple_run_and_cuts() {
        let mut l = MemoryLedger::new(PlayerId(0), CardMask::EMPTY);
        for cards in [
            &[51][..],
            &[50, 51],
            &[0, 1, 2, 3],
            &[0, 1, 4, 5, 8, 9],
            &[0, 1, 4, 5, 8, 9, 12, 13],
            &[40, 44, 47],
            &[36, 40, 47],
            &[44, 45, 47],
            &[4, 7, 11, 13, 14, 16, 19, 21, 43, 44, 48, 50, 51],
        ] {
            l.unseen_mask = CardMask(cards.iter().fold(0, |m, id| m | 1u64 << id));
            l.hand_counts = [0, cards.len() as u8, 0, 0];
            for target in [
                combo(&[49]),
                combo(&[51]),
                combo(&[48, 49]),
                combo(&[40, 41, 43]),
                combo(&[36, 40, 46]),
                combo(&[44, 45]),
                combo(&[20, 24, 28, 32]),
            ] {
                if target.mask.0 & l.unseen_mask.0 != 0 {
                    continue;
                }
                for forbid in [true, false] {
                    let legal = generate_legal_moves(&MoveGenContext {
                        hand: l.unseen_mask,
                        prev_combo: Some(target),
                        must_include_3_spades: false,
                        forbid_ending_with_2: forbid,
                        allow_pass_when_stuck: true,
                        is_cut_window_only: false,
                        bypass_pass_lock_4_pairs_only: false,
                    });
                    assert_eq!(
                        can_beat(&l, target, forbid),
                        legal.iter().any(|a| matches!(a, Action::Play(_))),
                        "{cards:?} {target:?} {forbid}"
                    );
                }
            }
        }
        l.unseen_mask = CardMask(15);
        l.hand_counts = [0, 2, 1, 1];
        assert!(!can_beat(&l, combo(&[51]), false));
    }

    #[test]
    fn pair_probability_uses_public_slot_counts_and_strict_majority() {
        assert!(!likely_pair(&[3, 1], 2)); // 3/6
        assert!(likely_pair(&[4, 1], 2)); // 6/10
        assert!(!likely_pair(&[2, 2, 2], 2)); // 3/15
        assert!(likely_pair(&[2, 2, 2], 3)); // 12/20
        assert!(!likely_pair(&[1, 1, 1], 3));
        assert!(!likely_pair(&[3, 3], 0));
    }
}
