use crate::{
    decomp::{has_consec_pairs_in_mask, has_quad_in_mask},
    BeliefModel, BotArchetype,
};
use tienlen_core::{AiView, ComboKind, PackedMove, PublicEvent, TWOS_MASK};

#[derive(Clone, Copy, Default, Debug)]
pub struct PlayerBehaviorProfile {
    pub games_played: u32,
    pub pig_hold_tendency: f32,
    pub bomb_trap_tendency: f32,
    pub combo_break_rate: f32,
    pub early_tempo_aggression: f32,
    pub endgame_pair_bias: f32,
    pub bluff_pass_rate: f32,
}
fn bomb(h: u64) -> bool {
    has_quad_in_mask(h) || has_consec_pairs_in_mask(h, 3)
}
impl PlayerBehaviorProfile {
    fn active(self, s: BotArchetype) -> bool {
        self.games_played >= 5 && s != BotArchetype::TempoAssassin
    }
    pub fn apply(self, b: &mut BeliefModel, s: BotArchetype) {
        if !self.active(s) || b.viewer.index() == 0 || !b.use_inference || b.hand_counts[0] == 0 {
            return;
        }
        let n = b.hand_counts[0];
        for c in 0..52 {
            if b.unseen_mask & (1 << c) == 0 {
                continue;
            }
            let mut factor = 1f32;
            if c >= 48 && n <= 9 && self.pig_hold_tendency > 0.7 && b.played_by[0] & TWOS_MASK == 0
            {
                factor += 0.25;
            }
            if c >= 36 && c < 48 {
                factor += 0.16 * (0.5 - self.early_tempo_aggression);
                if b.log_odds[0][c] < 0. {
                    factor += 0.2 * (self.bluff_pass_rate - 0.5);
                }
            }
            if c < 48 && (b.unseen_mask & (15u64 << (4 * (c / 4)))).count_ones() >= 2 {
                if n == 2 && self.endgame_pair_bias > 0.65 {
                    factor += 0.18;
                }
                if n >= 4 {
                    factor += 0.12 * (0.5 - self.combo_break_rate);
                }
            }
            let scale = factor.clamp(0.75, 1.25);
            b.exp_weights[0][c] *= scale as f64;
            b.log_odds[0][c] += scale.ln() / b.gibbs_temp.max(0.01);
        }
    }
    pub fn action_factor(self, v: &AiView, s: BotArchetype, m: PackedMove) -> f32 {
        if !self.active(s) || v.viewer.index() == 0 || v.public.hand_counts[0] == 0 {
            return 1.;
        }
        let mut f = 1f32;
        if s == BotArchetype::ControlTrap
            && self.pig_hold_tendency > 0.7
            // Keep a bomb intact before the hoarder reaches the endgame.
            // Take the cut when it arrives, even on the final exposed two.
            && ((v.public.played_cards_mask.0 | v.my_hand.0) & TWOS_MASK != TWOS_MASK
                || v.public.current_trick.is_some_and(|t|t.combo.mask.0&TWOS_MASK!=0))
            && bomb(v.my_hand.0)
        {
            if v.public
                .current_trick
                .is_some_and(|t| t.combo.mask.0 & TWOS_MASK != 0)
            {
                if m.to_combo().is_some_and(|c| c.is_bomb()) {
                    f += 0.25;
                }
            } else if bomb(v.my_hand.0 & !m.mask().0) {
                f += 0.2;
            } else {
                f -= 0.2;
            }
        }
        if s == BotArchetype::PredatorEV
            && self.endgame_pair_bias > 0.65
            && v.public.hand_counts[0] == 2
            && v.public.current_trick.is_none()
            && m.to_combo()
                .is_some_and(|c| c.kind == ComboKind::Pair && c.high_card < 36)
        {
            f -= 0.2;
        }
        if self.bomb_trap_tendency > 0.65
            && v.public.hand_counts[0] >= 6
            && m.to_combo()
                .is_some_and(|c| c.kind == ComboKind::Single && c.high_card >= 48)
        {
            let mut passes = 0;
            let mut short = false;
            for e in &v.public.event_history {
                match e {
                    PublicEvent::ComboPlayed { player, combo, .. } => {
                        short = combo.len() <= 2;
                        if player.index() == 0 {
                            passes = 0;
                        }
                    }
                    PublicEvent::Passed { player } if player.index() == 0 => {
                        if short {
                            passes += 1;
                        } else {
                            passes = 0;
                        }
                    }
                    _ => {}
                }
            }
            if passes >= 2 {
                f -= 0.25;
            }
        }
        f.clamp(0.75, 1.25)
    }
}
