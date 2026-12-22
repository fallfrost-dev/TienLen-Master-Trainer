use tienlen_core::{
    detect_toi_trang, pair_ranks12, present12, rank_counts_swar, rank_of, suit_of, AiView,
    CardMask, Combo, ComboKind, PlayerId, PublicEvent, RuleConfig, Xoshiro256PlusPlus,
    FULL_DECK_MASK, THREE_SPADES_BIT,
};

use crate::params::AiParams;

#[derive(Clone, Copy, Debug)]
struct ComboPassEvent {
    seat: usize,
    prev_combo: Combo,
    urgency: f32,
    /// Cards already played by `seat` strictly AFTER this pass event (`played_final & !played_at_event`).
    played_after: u64,
}

/// Public-observation-only Bayesian belief model and constrained Gibbs determinization sampler.
/// INVARIANT: Constructed strictly from `&AiView` — never reads hidden opponent hands.
#[derive(Clone, Debug)]
pub struct BeliefModel {
    pub viewer: PlayerId,
    pub my_hand: CardMask,
    pub unseen_mask: u64,
    pub hand_counts: [u8; 4],
    pub config: RuleConfig,
    pub is_first_game: bool,
    pub played_by: [u64; 4],
    pub forced_3s_seat: Option<usize>,
    pub forbidden_1card: [u64; 4],
    pub log_odds: [[f32; 52]; 4],
    pub(crate) exp_weights: [[f64; 52]; 4],
    combo_passes: Vec<ComboPassEvent>,
    pub gibbs_temp: f32,
    pub use_inference: bool,
}

impl BeliefModel {
    pub fn from_view(view: &AiView, params: &AiParams, use_inference: bool) -> Self {
        let unseen_mask = FULL_DECK_MASK & !view.my_hand.0 & !view.public.played_cards_mask.0;
        let mut played_by = [0u64; 4];
        let mut sim_counts = [13u8; 4];
        let mut forbidden_1card = [0u64; 4];
        let mut log_odds = [[0.0f32; 52]; 4];
        let mut raw_passes: Vec<(usize, Combo, f32, u64)> = Vec::with_capacity(16);

        let mut trick_combo: Option<Combo> = None;
        let mut trick_leader: usize = view.public.starting_player.index();

        for ev in &view.public.event_history {
            match *ev {
                PublicEvent::ComboPlayed {
                    player,
                    combo,
                    is_cut: _,
                } => {
                    let s = player.index();
                    let was_free_lead = trick_combo.is_none();
                    let prev_c = trick_combo;

                    played_by[s] |= combo.mask.0;
                    sim_counts[s] = sim_counts[s].saturating_sub(combo.len());

                    if use_inference && player != view.viewer {
                        if was_free_lead {
                            match combo.kind {
                                ComboKind::Single => {
                                    let r = rank_of(combo.high_card);
                                    if r < 12 {
                                        for suit in 0..4u8 {
                                            log_odds[s][(r * 4 + suit) as usize] -= 0.40;
                                        }
                                        if r <= 7 {
                                            if r > 0 {
                                                for suit in 0..4u8 {
                                                    log_odds[s][((r - 1) * 4 + suit) as usize] -=
                                                        0.12;
                                                }
                                            }
                                            for suit in 0..4u8 {
                                                log_odds[s][((r + 1) * 4 + suit) as usize] -= 0.12;
                                            }
                                        }
                                    }
                                }
                                ComboKind::Pair => {
                                    let r = rank_of(combo.high_card);
                                    for suit in 0..4u8 {
                                        log_odds[s][(r * 4 + suit) as usize] -= 0.35;
                                    }
                                }
                                ComboKind::Straight(len) => {
                                    let top_r = rank_of(combo.high_card);
                                    if top_r + 1 < 12 {
                                        for suit in 0..4u8 {
                                            log_odds[s][((top_r + 1) * 4 + suit) as usize] -= 0.35;
                                        }
                                    }
                                    let bot_r = top_r + 1 - len;
                                    if bot_r > 0 {
                                        for suit in 0..4u8 {
                                            log_odds[s][((bot_r - 1) * 4 + suit) as usize] -= 0.20;
                                        }
                                    }
                                }
                                _ => {}
                            }
                        } else if let Some(prev) = prev_c {
                            if combo.kind == ComboKind::Single && prev.kind == ComboKind::Single {
                                let pr = rank_of(prev.high_card);
                                let cr = rank_of(combo.high_card);
                                if cr >= pr + 4 && sim_counts[trick_leader] >= 5 {
                                    for id in (prev.high_card + 1)..combo.high_card {
                                        log_odds[s][id as usize] -= 0.30;
                                    }
                                }
                            }
                        }
                    }

                    trick_combo = Some(combo);
                    trick_leader = s;
                }
                PublicEvent::Passed { player } => {
                    let s = player.index();
                    if let Some(prev) = trick_combo {
                        if use_inference && player != view.viewer {
                            let leader_cnt = sim_counts[trick_leader].max(1) as f32;
                            let urgency = 1.0 + (2.0 * params.urgency_block_gain) / leader_cnt;

                            if prev.kind == ComboKind::Single {
                                if sim_counts[s] == 1 {
                                    // Hard invariant: 1-card pass ceiling on Single
                                    for c in (prev.high_card + 1)..48u8 {
                                        forbidden_1card[s] |= 1u64 << c;
                                    }
                                    if !view.public.config.forbid_ending_with_2 {
                                        for c in 48.max(prev.high_card + 1)..52u8 {
                                            forbidden_1card[s] |= 1u64 << c;
                                        }
                                    }
                                } else {
                                    let prev_r = rank_of(prev.high_card);
                                    let base_pen = if prev_r >= 9 { 0.55 } else { 0.30 } * urgency;
                                    for c in (prev.high_card + 1)..48u8 {
                                        log_odds[s][c as usize] -= base_pen;
                                    }
                                    if prev_r < 12 {
                                        let two_pen = if sim_counts[trick_leader] == 1
                                            && !view.public.config.forbid_ending_with_2
                                        {
                                            -2.0
                                        } else {
                                            -0.14
                                        };
                                        for c in 48..52u8 {
                                            log_odds[s][c as usize] += two_pen;
                                        }
                                    } else {
                                        for c in (prev.high_card + 1)..52u8 {
                                            log_odds[s][c as usize] -= 0.40 * urgency;
                                        }
                                    }
                                }
                            } else if sim_counts[s] >= prev.len() {
                                raw_passes.push((s, prev, urgency, played_by[s]));
                            }
                        }
                    }
                }
                PublicEvent::TrickWon { .. } => {
                    trick_combo = None;
                }
                PublicEvent::CutSettled { .. }
                | PublicEvent::PlayerFinished { .. }
                | PublicEvent::ToiTrangWon { .. } => {}
            }
        }

        // Clamp marginal log-odds and precompute exp weights once per decision.
        let mut exp_weights = [[1.0f64; 52]; 4];
        for (s, seat_lo) in log_odds.iter_mut().enumerate() {
            for (c, val) in seat_lo.iter_mut().enumerate() {
                *val = val.clamp(-10.0, 10.0);
                let scaled = (params.gibbs_temp * *val).clamp(-10.0, 10.0) as f64;
                let mut w = scaled.exp();
                if (forbidden_1card[s] & (1u64 << c)) != 0 {
                    w *= 1e-6;
                }
                exp_weights[s][c] = w;
            }
        }

        let mut combo_passes = Vec::with_capacity(raw_passes.len());
        for (seat, prev_combo, urgency, played_then) in raw_passes {
            combo_passes.push(ComboPassEvent {
                seat,
                prev_combo,
                urgency,
                played_after: played_by[seat] & !played_then,
            });
        }

        let forced_3s_seat = if view.public.is_first_game
            && view.public.config.must_play_3_spades_first_game
            && (unseen_mask & THREE_SPADES_BIT) != 0
            && view.public.starting_player != view.viewer
        {
            Some(view.public.starting_player.index())
        } else {
            None
        };

        Self {
            viewer: view.viewer,
            my_hand: view.my_hand,
            unseen_mask,
            hand_counts: view.public.hand_counts,
            config: view.public.config,
            is_first_game: view.public.is_first_game,
            played_by,
            forced_3s_seat,
            forbidden_1card,
            log_odds,
            exp_weights,
            combo_passes,
            gibbs_temp: params.gibbs_temp,
            use_inference,
        }
    }

    /// Samples a valid opponent hand partition consistent with `AiView`, hard invariants,
    /// and soft Bayesian beliefs (`O(52)` weighted start + symmetric 2-swap Metropolis Gibbs).
    pub fn sample_determinization(&self, rng: &mut Xoshiro256PlusPlus) -> [CardMask; 4] {
        let viewer_idx = self.viewer.index();
        let mut hands = [0u64; 4];
        hands[viewer_idx] = self.my_hand.0;

        let mut active_opps = [0usize; 3];
        let mut opp_count = 0usize;
        for s in 0..4usize {
            if s != viewer_idx && self.hand_counts[s] > 0 {
                active_opps[opp_count] = s;
                opp_count += 1;
            }
        }

        if opp_count == 0 {
            return [
                CardMask(hands[0]),
                CardMask(hands[1]),
                CardMask(hands[2]),
                CardMask(hands[3]),
            ];
        }

        // Exact single-opponent shortcut: zero hidden entropy!
        if opp_count == 1 {
            hands[active_opps[0]] = self.unseen_mask;
            return [
                CardMask(hands[0]),
                CardMask(hands[1]),
                CardMask(hands[2]),
                CardMask(hands[3]),
            ];
        }

        let mut rem_slots = self.hand_counts;
        rem_slots[viewer_idx] = 0;

        let mut remaining_unseen = self.unseen_mask;
        if let Some(f3) = self.forced_3s_seat {
            if (remaining_unseen & THREE_SPADES_BIT) != 0 && rem_slots[f3] > 0 {
                hands[f3] |= THREE_SPADES_BIT;
                remaining_unseen &= !THREE_SPADES_BIT;
                rem_slots[f3] -= 1;
            }
        }

        // Stage 1: Collect & shuffle remaining unseen cards, then weighted sequential assignment.
        let mut pool = [0u8; 39];
        let mut pool_len = 0usize;
        let mut m = remaining_unseen;
        while m != 0 {
            let id = m.trailing_zeros() as u8;
            m &= m - 1;
            pool[pool_len] = id;
            pool_len += 1;
        }
        for i in (1..pool_len).rev() {
            let j = rng.gen_range_usize(i + 1);
            pool.swap(i, j);
        }

        for &c in &pool[..pool_len] {
            let mut weights = [0.0f64; 3];
            let mut total_w = 0.0f64;
            for i in 0..opp_count {
                let s = active_opps[i];
                if rem_slots[s] == 0 {
                    continue;
                }
                let mut w = rem_slots[s] as f64;
                if self.use_inference {
                    w *= self.exp_weights[s][c as usize];
                }
                weights[i] = w;
                total_w += w;
            }

            let chosen_slot = if total_w > 0.0 {
                let r = next_unit_f64(rng) * total_w;
                let mut acc = 0.0f64;
                let mut sel = opp_count - 1;
                for (i, &w) in weights[..opp_count].iter().enumerate() {
                    if w <= 0.0 {
                        continue;
                    }
                    acc += w;
                    if r <= acc {
                        sel = i;
                        break;
                    }
                }
                active_opps[sel]
            } else {
                active_opps[0]
            };

            hands[chosen_slot] |= 1u64 << c;
            rem_slots[chosen_slot] -= 1;
        }

        if !self.use_inference {
            return [
                CardMask(hands[0]),
                CardMask(hands[1]),
                CardMask(hands[2]),
                CardMask(hands[3]),
            ];
        }

        // Stage 2: Symmetric 2-Swap Metropolis Gibbs Refinement (`K = 28` swaps).
        let locked_3s = if self.forced_3s_seat.is_some() {
            THREE_SPADES_BIT
        } else {
            0
        };

        let mut cur_hard = [0u8; 4];
        let mut cur_pass_e = [0.0f32; 4];
        let mut has_hard_violation = false;
        for &s in &active_opps[..opp_count] {
            cur_hard[s] = self.seat_hard_violations(s, hands[s]);
            if cur_hard[s] > 0 {
                has_hard_violation = true;
            }
            cur_pass_e[s] = self.seat_combo_pass_energy(s, hands[s]);
        }

        // Fast path: when no combo pass constraints and zero hard violations exist,
        // Stage 1 sequential weighted sampling already tracks marginals accurately; run fewer swaps.
        let num_swaps = if !has_hard_violation && self.combo_passes.is_empty() {
            6
        } else {
            20
        };

        let mut swappable = [0usize; 3];
        let mut sw_len = 0usize;
        for &s in &active_opps[..opp_count] {
            if (hands[s] & !locked_3s) != 0 {
                swappable[sw_len] = s;
                sw_len += 1;
            }
        }

        if sw_len >= 2 {
            for _ in 0..num_swaps {
                let i1 = rng.gen_range_usize(sw_len);
                let mut i2 = rng.gen_range_usize(sw_len - 1);
                if i2 >= i1 {
                    i2 += 1;
                }
                let s1 = swappable[i1];
                let s2 = swappable[i2];

                let m1 = hands[s1] & !locked_3s;
                let m2 = hands[s2] & !locked_3s;
                let c1 = pick_random_set_bit(m1, rng);
                let c2 = pick_random_set_bit(m2, rng);

                let new_h1 = (hands[s1] ^ (1u64 << c1)) | (1u64 << c2);
                let new_h2 = (hands[s2] ^ (1u64 << c2)) | (1u64 << c1);

                let h_old = cur_hard[s1] + cur_hard[s2];
                let nh1 = self.seat_hard_violations(s1, new_h1);
                let nh2 = self.seat_hard_violations(s2, new_h2);
                let h_new = nh1 + nh2;

                if h_new > h_old {
                    continue;
                }

                let np1 = self.seat_combo_pass_energy(s1, new_h1);
                let np2 = self.seat_combo_pass_energy(s2, new_h2);

                let accept = if h_new < h_old {
                    true
                } else {
                    let delta_marg = self.gibbs_temp
                        * ((self.log_odds[s1][c2 as usize] - self.log_odds[s1][c1 as usize])
                            + (self.log_odds[s2][c1 as usize] - self.log_odds[s2][c2 as usize]));
                    let delta_pass = (np1 + np2) - (cur_pass_e[s1] + cur_pass_e[s2]);
                    let delta_e = delta_marg + delta_pass;
                    if delta_e >= 0.0 {
                        true
                    } else {
                        next_unit_f64(rng) < (delta_e as f64).exp()
                    }
                };

                if accept {
                    hands[s1] = new_h1;
                    hands[s2] = new_h2;
                    cur_hard[s1] = nh1;
                    cur_hard[s2] = nh2;
                    cur_pass_e[s1] = np1;
                    cur_pass_e[s2] = np2;
                }
            }
        }

        [
            CardMask(hands[0]),
            CardMask(hands[1]),
            CardMask(hands[2]),
            CardMask(hands[3]),
        ]
    }

    #[inline]
    fn seat_hard_violations(&self, seat: usize, hand: u64) -> u8 {
        let mut v = (hand & self.forbidden_1card[seat]).count_ones() as u8;
        if self.config.enable_toi_trang {
            let init_hand = CardMask(hand | self.played_by[seat]);
            if init_hand.len() == 13
                && detect_toi_trang(init_hand, &self.config, self.is_first_game).is_some()
            {
                v += 1;
            }
        }
        v
    }

    fn seat_combo_pass_energy(&self, seat: usize, hand: u64) -> f32 {
        if self.combo_passes.is_empty() {
            return 0.0;
        }
        let mut energy = 0.0f32;
        for ev in &self.combo_passes {
            if ev.seat != seat {
                continue;
            }
            let h_then = hand | ev.played_after;
            if could_beat_combo(h_then, ev.prev_combo) {
                let w = match ev.prev_combo.kind {
                    ComboKind::Pair if rank_of(ev.prev_combo.high_card) == 12 => -2.0,
                    ComboKind::Pair if (3..=4).contains(&h_then.count_ones())
                        && (4..=9).contains(&rank_of(ev.prev_combo.high_card)) => -1.5 * ev.urgency,
                    ComboKind::Pair => -0.75 * ev.urgency,
                    ComboKind::Triple => -1.35 * ev.urgency,
                    ComboKind::Straight(_) => -0.80 * ev.urgency,
                    ComboKind::ConsecutivePairs(_) | ComboKind::Quad => -0.50,
                    ComboKind::Single => 0.0,
                };
                energy += w;
            }
        }
        energy
    }
}

fn could_beat_combo(hand: u64, prev: Combo) -> bool {
    let counts = rank_counts_swar(hand);
    let pr = rank_of(prev.high_card);
    let ps = suit_of(prev.high_card);

    match prev.kind {
        ComboKind::Single => false,
        ComboKind::Pair => {
            let mut r = pr;
            while r < 13 {
                if ((counts >> (r * 4)) & 0xF) >= 2 {
                    if r > pr {
                        return true;
                    }
                    let nib = ((hand >> (r * 4)) & 0xF) as u8;
                    if (31 - nib.leading_zeros()) as u8 > ps {
                        return true;
                    }
                }
                r += 1;
            }
            false
        }
        ComboKind::Triple => {
            let mut r = pr + 1;
            while r < 13 {
                if ((counts >> (r * 4)) & 0xF) >= 3 {
                    return true;
                }
                r += 1;
            }
            false
        }
        ComboKind::Straight(len) => {
            let p12 = present12(hand);
            let min_s = (pr + 1).saturating_sub(len);
            let max_s = 12u8.saturating_sub(len);
            let mut s = min_s;
            while s <= max_s {
                let run = ((1u16 << len) - 1) << s;
                if (p12 & run) == run {
                    let top_r = s + len - 1;
                    if top_r > pr {
                        return true;
                    }
                    if top_r == pr {
                        let nib = ((hand >> (top_r * 4)) & 0xF) as u8;
                        if ps < 3 && (nib >> (ps + 1)) != 0 {
                            return true;
                        }
                    }
                }
                s += 1;
            }
            false
        }
        ComboKind::Quad | ComboKind::ConsecutivePairs(_) => {
            let p2 = pair_ranks12(hand);
            (p2 & (p2 >> 1) & (p2 >> 2) & (p2 >> 3)) != 0
        }
    }
}

#[inline]
pub fn next_unit_f64(rng: &mut Xoshiro256PlusPlus) -> f64 {
    (rng.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}

#[inline]
fn pick_random_set_bit(mask: u64, rng: &mut Xoshiro256PlusPlus) -> u8 {
    let cnt = mask.count_ones() as usize;
    let target = rng.gen_range_usize(cnt);
    let mut m = mask;
    let mut i = 0usize;
    while m != 0 {
        let id = m.trailing_zeros() as u8;
        if i == target {
            return id;
        }
        m &= m - 1;
        i += 1;
    }
    mask.trailing_zeros() as u8
}
