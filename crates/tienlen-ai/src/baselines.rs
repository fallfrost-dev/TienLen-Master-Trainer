use tienlen_core::{
    cut_value, is_cut, rank_counts_swar, rank_of, Action, AiAgent, AiView, CardMask, Combo,
    ComboKind, MoveList, PublicPhase, Xoshiro256PlusPlus, FULL_DECK_MASK, TWOS_MASK,
};

use crate::belief::BeliefModel;
use crate::decomp::{
    analyze_hand, collapse_canonical_moves, find_guaranteed_win, is_strict_boss,
};
use crate::ismcts::hash_ai_view;
use crate::params::{AiParams, BotArchetype};
use crate::sim::SimState;

/// Tier 1 Baseline: Uniform random legal move selection.
pub struct RandomBot {
    rng: Xoshiro256PlusPlus,
}

impl RandomBot {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Xoshiro256PlusPlus::from_seed(seed),
        }
    }
}

impl AiAgent for RandomBot {
    fn choose_action(&mut self, view: &AiView) -> Action {
        if view.legal_actions.len() == 1 {
            return view.legal_actions[0];
        }
        let idx = self.rng.gen_range_usize(view.legal_actions.len());
        view.legal_actions[idx]
    }
}

/// Tier 2 Baseline: Greedy lowest-rank beat without structural hand planning.
pub struct GreedyLowestBot;

impl AiAgent for GreedyLowestBot {
    fn choose_action(&mut self, view: &AiView) -> Action {
        if view.legal_actions.len() == 1 {
            return view.legal_actions[0];
        }
        let mut best_play: Option<Combo> = None;
        for &act in &view.legal_actions {
            if let Action::Play(c) = act {
                if c.mask == view.my_hand {
                    return act;
                }
                let replace = match best_play {
                    None => true,
                    Some(prev) => {
                        if view.public.current_trick.is_none() {
                            (c.high_card, core::cmp::Reverse(c.len()))
                                < (prev.high_card, core::cmp::Reverse(prev.len()))
                        } else {
                            (c.high_card, c.len()) < (prev.high_card, prev.len())
                        }
                    }
                };
                if replace {
                    best_play = Some(c);
                }
            }
        }
        match best_play {
            Some(c) => Action::Play(c),
            None => view.legal_actions[0],
        }
    }
}

/// Tier 3 Baseline (`RuleMaster`): Hand-crafted decomposition + boss + cut heuristics,
/// with NO SO-ISMCTS tree search, NO Bayesian Gibbs inference, and NO multi-agent Endgame solver.
pub struct HeuristicDecompBot {
    pub params: AiParams,
}

impl HeuristicDecompBot {
    pub fn new(style: BotArchetype) -> Self {
        Self {
            params: AiParams::for_style(style),
        }
    }
}

impl AiAgent for HeuristicDecompBot {
    fn choose_action(&mut self, view: &AiView) -> Action {
        if view.legal_actions.len() == 1 {
            return view.legal_actions[0];
        }
        if let Some(win) = find_guaranteed_win(view) {
            return win;
        }
        pick_heuristic_view_action(view, &self.params)
    }
}

pub fn pick_heuristic_view_action(view: &AiView, params: &AiParams) -> Action {
    let viewer = view.viewer.index();
    let unseen = FULL_DECK_MASK & !view.my_hand.0 & !view.public.played_cards_mask.0;
    let counts = rank_counts_swar(view.my_hand.0);
    let max_opp = (0..4usize)
        .filter(|&s| s != viewer)
        .map(|s| view.public.hand_counts[s])
        .max()
        .unwrap_or(0);
    let min_opp = (0..4usize)
        .filter(|&s| s != viewer && view.public.hand_counts[s] > 0)
        .map(|s| view.public.hand_counts[s])
        .min()
        .unwrap_or(13);
    let passed_mask = view
        .public
        .current_trick
        .as_ref()
        .map_or(0, |t| t.passed_mask);
    let max_non_passed = (0..4usize)
        .filter(|&s| s != viewer && (passed_mask & (1u8 << s)) == 0)
        .map(|s| view.public.hand_counts[s])
        .max()
        .unwrap_or(0);

    let mut raw = MoveList::new();
    tienlen_core::legal_moves_into_from_view(view.viewer, view.my_hand, &view.public, &mut raw);
    let mut canon = MoveList::new();
    let must_3s = view.public.config.must_play_3_spades_first_game
        && view.public.is_first_game
        && view.public.played_cards_mask.is_empty()
        && view.public.current_trick.is_none();
    collapse_canonical_moves(
        &raw,
        view.my_hand,
        unseen,
        must_3s,
        view.public.config.forbid_ending_with_2,
        &mut canon,
    );

    let base_eff = analyze_hand(
        view.my_hand,
        unseen,
        max_opp,
        max_non_passed,
        &view.public.config,
    )
    .effective_turns_x100 as f32
        / 100.0;

    let mut best_act = view.legal_actions[0];
    let mut best_score = f32::NEG_INFINITY;

    for &pm in canon.as_slice() {
        let act = pm.to_action();
        let sc = match act {
            Action::DeclineCutWindow => {
                if let Some(t) = &view.public.current_trick {
                    let leader_c = view.public.hand_counts[t.last_player.index()];
                    let pen = t.pending_cut.map_or(0, |pc| pc.accumulated_penalty)
                        + cut_value(t.combo, &view.public.config.penalties);
                    if leader_c <= 4 || pen >= 9 {
                        -20.0
                    } else {
                        1.0
                    }
                } else {
                    0.0
                }
            }
            Action::Pass => {
                if let Some(t) = &view.public.current_trick {
                    let leader_c = view.public.hand_counts[t.last_player.index()];
                    if leader_c <= 2 {
                        -15.0 * params.urgency_block_gain
                    } else if leader_c <= 4 {
                        -3.0 * params.urgency_block_gain
                    } else {
                        0.4 + params.pass_sandbag_bias * 0.6
                    }
                } else {
                    -100.0
                }
            }
            Action::Play(c) => {
                if c.mask == view.my_hand {
                    return Action::Play(c);
                }
                let rem = CardMask(view.my_hand.0 & !c.mask.0);
                let rem_eff = analyze_hand(
                    rem,
                    unseen,
                    max_opp,
                    max_opp,
                    &view.public.config,
                )
                .effective_turns_x100 as f32
                    / 100.0;
                let turn_gain = (base_eff - rem_eff) * params.eff_turn_weight * 3.0;
                let is_2 = (c.mask.0 & TWOS_MASK) != 0;
                let r = rank_of(c.high_card);
                let r_cnt = ((counts >> (r * 4)) & 0xF) as u8;
                let split = match c.kind {
                    ComboKind::Single if r_cnt >= 2 => 1.5 * params.split_penalty,
                    ComboKind::Pair if r_cnt >= 3 => 1.2 * params.split_penalty,
                    ComboKind::Triple if r_cnt == 4 => 3.5 * params.split_penalty,
                    _ => 0.0,
                };
                let boss = is_strict_boss(
                    c,
                    unseen,
                    max_opp,
                    max_non_passed,
                    view.public.config.four_pairs_no_turn_needed,
                    view.public.current_trick.is_some(),
                );
                if let Some(t) = &view.public.current_trick {
                    let cut = is_cut(c, Some(t.combo));
                    let cut_b = if cut {
                        cut_value(t.combo, &view.public.config.penalties) as f32 * 0.4 * params.cut_ev_threshold
                            - 1.5 * params.bomb_trap_bias
                    } else {
                        0.0
                    };
                    let two_p = if is_2 && min_opp >= 5 {
                        2.5 * params.two_preservation
                    } else {
                        0.0
                    };
                    let urg = if view.public.hand_counts[t.last_player.index()] <= 3 {
                        2.5 * params.urgency_block_gain
                    } else {
                        0.0
                    };
                    turn_gain + cut_b + urg + if boss { params.boss_control_bonus } else { 0.0 }
                        - (c.high_card as f32 * 0.08)
                        - split
                        - two_p
                } else {
                    let len_b = (c.len() as f32 - 1.0) * (0.8 + 0.4 * params.shed_length_bias);
                    let bomb_p = if c.is_bomb() && view.my_hand.len() > c.len() + 2 {
                        5.0 * params.bomb_trap_bias
                    } else {
                        0.0
                    };
                    let two_p = if is_2 && min_opp >= 4 {
                        3.5 * params.two_preservation
                    } else {
                        0.0
                    };
                    turn_gain + len_b - (r as f32 * 0.35) - split - bomb_p - two_p
                }
            }
        };
        if sc > best_score {
            best_score = sc;
            best_act = act;
        }
    }
    best_act
}

/// Tier 4 Baseline (`FlatPIMC`): Naive flat 1-ply Perfect Information Monte Carlo
/// with uniform determinizations, greedy rollouts, no Bayesian belief, no tree search, no Endgame solver.
pub struct FlatPimcBot {
    pub determinizations: u32,
    pub seed: u64,
}

impl FlatPimcBot {
    pub fn new(determinizations: u32, seed: u64) -> Self {
        Self {
            determinizations,
            seed,
        }
    }
}

impl AiAgent for FlatPimcBot {
    fn choose_action(&mut self, view: &AiView) -> Action {
        if view.legal_actions.len() == 1 {
            return view.legal_actions[0];
        }
        let viewer = view.viewer.index() as u8;
        let unseen = FULL_DECK_MASK & !view.my_hand.0 & !view.public.played_cards_mask.0;
        let mut raw = MoveList::new();
        tienlen_core::legal_moves_into_from_view(view.viewer, view.my_hand, &view.public, &mut raw);
        let mut canon = MoveList::new();
        let must_3s = view.public.config.must_play_3_spades_first_game
            && view.public.is_first_game
            && view.public.played_cards_mask.is_empty()
            && view.public.current_trick.is_none();
        collapse_canonical_moves(
            &raw,
            view.my_hand,
            unseen,
            must_3s,
            view.public.config.forbid_ending_with_2,
            &mut canon,
        );

        let cands = canon.as_slice();
        if cands.len() <= 1 {
            return cands.first().map_or(view.legal_actions[0], |pm| pm.to_action());
        }

        let flat_belief = BeliefModel::from_view(view, &AiParams::for_style(BotArchetype::PredatorEV), false);
        let mut rng = Xoshiro256PlusPlus::from_seed(self.seed ^ hash_ai_view(view));
        let mut sums = vec![0i64; cands.len()];
        let mut moves = MoveList::new();

        let dets = self.determinizations.max(4);
        for _ in 0..dets {
            let hands = flat_belief.sample_determinization(&mut rng);
            let root = SimState::from_view(view, hands);
            for (i, &pm) in cands.iter().enumerate() {
                let mut sim = root;
                sim.step_packed(pm);
                let mut plies = 0usize;
                while !sim.is_terminal() && plies < 160 {
                    sim.legal_moves_into(&mut moves);
                    let sl = moves.as_slice();
                    if sl.is_empty() {
                        break;
                    }
                    // Simple lowest-card greedy playout
                    let mut chosen = sl[0];
                    for &m in sl {
                        if m.is_play() && (!chosen.is_play() || m.high_card() < chosen.high_card()) {
                            chosen = m;
                        }
                    }
                    sim.step_packed(chosen);
                    plies += 1;
                }
                sums[i] += (sim.final_scores[viewer as usize] - root.public_scores_delta[viewer as usize]) as i64;
            }
        }

        let mut best_i = 0usize;
        for i in 1..cands.len() {
            if sums[i] > sums[best_i] {
                best_i = i;
            }
        }
        cands[best_i].to_action()
    }
}

/// Tier 5 Baseline (`UntunedIsmcts`): Uniform SO-ISMCTS without priors, without Bayesian Gibbs inference,
/// without guided rollouts, and without Endgame exact solver.
pub struct UntunedIsmctsBot {
    pub iterations: u32,
    pub seed: u64,
}

impl UntunedIsmctsBot {
    pub fn new(iterations: u32, seed: u64) -> Self {
        Self { iterations, seed }
    }
}

impl AiAgent for UntunedIsmctsBot {
    fn choose_action(&mut self, view: &AiView) -> Action {
        if view.legal_actions.len() == 1 {
            return view.legal_actions[0];
        }
        let viewer = view.viewer.index() as u8;
        let unseen = FULL_DECK_MASK & !view.my_hand.0 & !view.public.played_cards_mask.0;
        let mut raw = MoveList::new();
        tienlen_core::legal_moves_into_from_view(view.viewer, view.my_hand, &view.public, &mut raw);
        let mut canon = MoveList::new();
        let must_3s = view.public.config.must_play_3_spades_first_game
            && view.public.is_first_game
            && view.public.played_cards_mask.is_empty()
            && view.public.current_trick.is_none();
        collapse_canonical_moves(
            &raw,
            view.my_hand,
            unseen,
            must_3s,
            view.public.config.forbid_ending_with_2,
            &mut canon,
        );
        let root_cands = canon.as_slice();
        if root_cands.len() <= 1 {
            return root_cands.first().map_or(view.legal_actions[0], |pm| pm.to_action());
        }

        let flat_belief = BeliefModel::from_view(view, &AiParams::for_style(BotArchetype::PredatorEV), false);
        let mut rng = Xoshiro256PlusPlus::from_seed(self.seed ^ hash_ai_view(view));
        let mut visits = vec![0u32; root_cands.len()];
        let mut avail = vec![0u32; root_cands.len()];
        let mut totals = vec![0.0f64; root_cands.len()];
        let mut moves = MoveList::new();

        for _ in 0..self.iterations.max(root_cands.len() as u32) {
            let hands = flat_belief.sample_determinization(&mut rng);
            let root = SimState::from_view(view, hands);
            for a in &mut avail {
                *a += 1;
            }
            // Root availability-adjusted UCB1 selection + uniform random rollout
            let mut best_i = 0usize;
            let mut best_ucb = f64::NEG_INFINITY;
            for i in 0..root_cands.len() {
                if visits[i] == 0 {
                    best_i = i;
                    break;
                }
                let q = totals[i] / visits[i] as f64;
                let u = 1.41 * ((avail[i] as f64).ln() / visits[i] as f64).sqrt();
                if q + u > best_ucb {
                    best_ucb = q + u;
                    best_i = i;
                }
            }
            let mut sim = root;
            sim.step_packed(root_cands[best_i]);
            let mut plies = 0usize;
            while !sim.is_terminal() && plies < 160 {
                sim.legal_moves_into(&mut moves);
                let sl = moves.as_slice();
                if sl.is_empty() {
                    break;
                }
                let r_idx = rng.gen_range_usize(sl.len());
                sim.step_packed(sl[r_idx]);
                plies += 1;
            }
            let delta = (sim.final_scores[viewer as usize] - root.public_scores_delta[viewer as usize]) as f64;
            visits[best_i] += 1;
            totals[best_i] += (delta / 60.0).clamp(-2.0, 2.0);
        }

        let mut best_i = 0usize;
        for i in 1..root_cands.len() {
            if visits[i] > visits[best_i] {
                best_i = i;
            }
        }
        root_cands[best_i].to_action()
    }
}

#[allow(dead_code)]
fn _keep_phase(_p: PublicPhase) {}
