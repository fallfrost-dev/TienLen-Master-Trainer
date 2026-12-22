use crate::{
    decomp::{has_consec_pairs_in_mask, has_quad_in_mask},
    BeliefModel, BotArchetype,
};
use tienlen_core::{
    rank_mask, rank_of, AiView, CardMask, Combo, ComboKind, MoveList, PackedMove,
    Xoshiro256PlusPlus, TWOS_MASK,
};

#[derive(Default)]
pub struct TableSignals {
    pub active: bool,
    pub bomb: f32,
    pub shapes: [[f32; 6]; 4],
}
fn shape(hand: CardMask) -> Option<usize> {
    match (hand.len(), Combo::from_mask(hand).map(|c| c.kind)) {
        (2, Some(ComboKind::Pair)) => Some(0),
        (2, _) => Some(1),
        (3, Some(ComboKind::Triple)) => Some(2),
        (3, Some(ComboKind::Straight(3))) => Some(3),
        (3, _) if (0..13).any(|r| (hand.0 & rank_mask(r)).count_ones() == 2) => Some(4),
        (3, _) => Some(5),
        _ => None,
    }
}
impl TableSignals {
    pub fn estimate(v: &AiView, b: &BeliefModel, rng: &mut Xoshiro256PlusPlus, solve_shapes: bool) -> Self {
        let mut t = Self {
            active: v.public.hand_counts.iter().any(|&n| n > 0 && n <= 5),
            ..Default::default()
        };
        if !t.active
            && v.my_hand.0 & TWOS_MASK == 0
            && !has_quad_in_mask(v.my_hand.0)
            && !has_consec_pairs_in_mask(v.my_hand.0, 3)
        {
            return t;
        }
        for _ in 0..32 {
            let hands = b.sample_determinization(rng);
            let mut bomb = false;
            for (s, h) in hands.iter().enumerate() {
                if s == v.viewer.index() {
                    continue;
                }
                if solve_shapes {
                    if let Some(i) = shape(*h) { t.shapes[s][i] += 1. / 32.; }
                }
                bomb |= has_quad_in_mask(h.0) || has_consec_pairs_in_mask(h.0, 3);
            }
            t.bomb += f32::from(bomb) / 32.;
        }
        t
    }
}
fn splits(v: &AiView, m: PackedMove) -> bool {
    m.to_combo().is_some_and(|c| c.kind==ComboKind::Single &&
 ((rank_mask(rank_of(c.high_card))&v.my_hand.0).count_ones()>1 ||
 v.legal_actions.iter().any(|a|matches!(a,tienlen_core::Action::Play(other) if matches!(other.kind,ComboKind::Straight(4..)) && other.mask.0&c.mask.0!=0))))
}
pub fn prune_dominated_moves(v: &AiView, moves: &mut MoveList, t: &TableSignals) {
    if t.active || v.my_hand.len() == 13 || moves.len() < 2 {
        return;
    }
    let singles: Vec<_> = moves
        .iter()
        .copied()
        .filter(|&m| m.tag() == 0 && !splits(v, m))
        .collect();
    if singles.is_empty() {
        return;
    }
    let original = *moves;
    moves.clear();
    for &m in original.iter() {
        let rank = rank_of(m.high_card());
        if rank < 7
            && splits(v, m)
            && singles
                .iter()
                .any(|s| rank.abs_diff(rank_of(s.high_card())) <= 1)
        {
            continue;
        }
        moves.push(m);
    }
}
pub trait BotPolicy {
    fn prior(self, m: PackedMove, holding: bool) -> f32;
    fn rollout(self, m: PackedMove, early: bool) -> f32;
    fn objective(self, won: bool, cut: i32) -> f64;
}
impl BotPolicy for BotArchetype {
    fn prior(self, m: PackedMove, holding: bool) -> f32 {
        match self {
            Self::TempoAssassin => 0.14 * m.mask().len() as f32,
            Self::ControlTrap if holding && m.is_pass() => 0.35,
            Self::ControlTrap if holding && m.tag() == 0 && m.high_card() < 24 => 0.12,
            _ => 0.,
        }
    }
    fn rollout(self, m: PackedMove, early: bool) -> f32 {
        match self {
            Self::TempoAssassin => {
                if m.is_pass() {
                    -0.8
                } else {
                    0.3 * m.mask().len() as f32
                }
            }
            Self::ControlTrap
                if early
                    && (m.mask().0 & TWOS_MASK != 0
                        || m.to_combo().is_some_and(|c| c.is_bomb())) =>
            {
                -1.4
            }
            _ => 0.,
        }
    }
    fn objective(self, won: bool, cut: i32) -> f64 {
        match self {
            Self::TempoAssassin => {
                if won {
                    0.18
                } else {
                    0.
                }
            }
            Self::ControlTrap => 0.02 * (cut as f64).clamp(-4., 4.),
            _ => 0.,
        }
    }
}
pub fn adjust(
    profile:crate::behavior::PlayerBehaviorProfile,
    modules: u8,
    v: &AiView,
    t: &TableSignals,
    style: BotArchetype,
    candidates: &[(PackedMove, Option<u8>)],
    priors: &mut [f32; 64],
) {
    let counts = v.public.hand_counts;
    let me = v.viewer.index();
    let Some(next) = (1..4).map(|i| (me + i) % 4).find(|&i| counts[i] > 0) else {
        return;
    };
    let holding = v.my_hand.0 & TWOS_MASK != 0
        || has_quad_in_mask(v.my_hand.0)
        || has_consec_pairs_in_mask(v.my_hand.0, 3);
    let mut sum = 0.;
    for (i, &(m, _)) in candidates.iter().enumerate() {
        let mut bonus = style.prior(m, holding);
        if modules & 2 != 0 && v.public.current_trick.is_none() {
            if m.mask().len() == 2 && counts[next] == 2 {
                bonus -= 2. * t.shapes[next][0];
            }
            if m.mask().len() == 3 && counts[next] == 3 {
                bonus -= t.shapes[next][2] + t.shapes[next][3];
            }
        }
        if modules & 4 != 0 {
            if t.active && counts[me] == 13 {
                bonus += if m.is_pass() { -3.3 } else { 1.65 };
            }
            if let Some(c) = m.to_combo() {
                let r = rank_of(c.high_card);
                if counts[next] <= 2 && v.public.current_trick.is_none() && c.mask != v.my_hand {
                    bonus += if c.len() == 1 && r < 7 {
                        -3.0
                    } else if c.len() == 2 {
                        1.5
                    } else {
                        1.2
                    };
                }

                if counts[next] == 13 && r >= 9 && v.public.current_trick.is_some() {
                    bonus += 0.35;
                }
                if c.mask.0 & TWOS_MASK != 0 && t.active {
                    bonus += 0.7;
                }
                if (c.mask.0 & TWOS_MASK != 0 || c.is_bomb()) && t.bomb > 0.25 {
                    bonus -= 1.6 * t.bomb;
                }
                if !t.active
                    && counts[me] > 7
                    && v.public.current_trick.is_some()
                    && r >= 11
                    && candidates
                        .iter()
                        .any(|(alt, _)| alt.is_play() && alt.high_card() < 44)
                {
                    bonus -= 0.8;
                }
                if style == BotArchetype::PredatorEV && counts[next] <= 2 && c.len() > 1 {
                    bonus += 0.5;
                }
            }
        }
        priors[i] *= bonus.exp() * profile.action_factor(v,style,m);
        sum += priors[i];
    }
    for p in &mut priors[..candidates.len()] {
        // A softmax close to zero can leave a legal reply entirely unexplored.
        *p = 0.80 * *p / sum + 0.20 / candidates.len() as f32;
    }
}
#[test]
fn distinguish_small_hands() {
    for (i, mask) in [3, 17, 7, 273, 19, 4113].into_iter().enumerate() {
        assert_eq!(shape(CardMask(mask)), Some(i));
    }
}
