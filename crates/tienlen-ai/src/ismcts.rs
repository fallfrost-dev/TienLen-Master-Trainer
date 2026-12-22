use tienlen_core::{
    cut_value, is_cut, rank_counts_swar, rank_of, Action, AiAgent, AiView, CardMask, ComboKind,
    GameMode, MoveList, PackedMove, PlayerId, PublicPhase, SplitMix64, Xoshiro256PlusPlus,
    FULL_DECK_MASK, TWOS_MASK,
};

use crate::belief::{next_unit_f64, BeliefModel};
use crate::decomp::{
    analyze_hand, collapse_canonical_moves, find_guaranteed_win, is_strict_boss,
};
use crate::endgame::{solve_root_endgame, EndgameSolver};
use crate::params::{AiConfig, AiParams, AiRootMoveEval, AiSearchStats, BotArchetype, SolverKind};
use crate::sim::SimState;
use crate::threat::{self,BotPolicy,TableSignals};

#[derive(Clone, Debug)]
struct EdgeStats {
    mv: PackedMove,
    /// When `mv` is an opponent's silent `4-Pairs` cut during an implicit `CutWindow` overlay,
    /// `cut_actor` identifies that opponent seat; `None` for normal `sim.current_turn` moves.
    cut_actor: Option<u8>,
    child: Option<usize>,
    visits: u32,
    avail: u32,
    total_value: [f64; 4],
}

impl EdgeStats {
    #[inline]
    fn new(mv: PackedMove, cut_actor: Option<u8>) -> Self {
        Self {
            mv,
            cut_actor,
            child: None,
            visits: 0,
            avail: 0,
            total_value: [0.0; 4],
        }
    }
}

#[derive(Clone, Debug, Default)]
struct TreeNode {
    edges: Vec<EdgeStats>,
    visits: u32,
}

/// Master AI engine implementing `AiAgent` strictly over public `&AiView`.
/// Combines:
/// 1. 1-player Forced-Win Proof Search (`find_guaranteed_win`)
/// 2. Hybrid Endgame Exact Solver (Paranoid Alpha-Beta + MaxN + 64-bit Zobrist TT)
/// 3. Bayesian Belief-State Inference + Symmetric 2-Swap Gibbs Determinization
/// 4. Availability-Adjusted PUCT SO-ISMCTS with Separable Hand Decomposition priors
pub struct MasterAi {
    pub config: AiConfig,
    /// Ablation bits: pruning, threat solver, table features.
    pub modules: u8,
    pub profile: crate::behavior::PlayerBehaviorProfile,
    rng: Xoshiro256PlusPlus,
    solver: EndgameSolver,
    last_stats: Option<AiSearchStats>,
}

impl MasterAi {
    pub fn new(config: AiConfig) -> Self {
        let rng = Xoshiro256PlusPlus::from_seed(config.seed ^ 0x4D41_5354_4552_4149);
        Self {
            config,
            modules: 5,
            profile: Default::default(),
            rng,
            solver: EndgameSolver::new(),
            last_stats: None,
        }
    }

    pub fn for_style(style: BotArchetype, seed: u64) -> Self {
        Self::new(AiConfig::master(style, seed))
    }

    pub fn set_stop_check(&mut self, check:fn()->bool) {
        self.solver.expired=Some(check);
    }

    pub fn last_search_stats(&self) -> Option<&AiSearchStats> {
        self.last_stats.as_ref()
    }

    /// Selects the optimal legal action and returns detailed search telemetry.
    /// Deterministic across native and `wasm32-unknown-unknown` given `(config, view)`.
    pub fn choose_action_with_stats(&mut self, view: &AiView) -> (Action, AiSearchStats) {
        debug_assert!(!view.legal_actions.is_empty());

        #[cfg(not(target_arch = "wasm32"))]
        let t_start = std::time::Instant::now();

        let finish_stats = |#[allow(unused_mut)] mut stats: AiSearchStats| {
            #[cfg(not(target_arch = "wasm32"))]
            {
                stats.elapsed_ms = t_start.elapsed().as_millis().min(u32::MAX as u128) as u32;
            }
            stats
        };

        // 0. Trivial forced single action
        if view.legal_actions.len() == 1 {
            let act = view.legal_actions[0];
            let stats = finish_stats(AiSearchStats {
                iterations: 0,
                determinizations: 0,
                solver_used: SolverKind::ForcedWin,
                elapsed_ms: 0,
                root_top_moves: vec![AiRootMoveEval {
                    action: act,
                    visits: 1,
                    mean_value: 0.0,
                }],
            });
            self.last_stats = Some(stats.clone());
            return (act, stats);
        }

        // 1. 1-Player Guaranteed-Win / Immediate-Out Proof Search (< 2 us)
        if let Some(win_act) = find_guaranteed_win(view) {
            let stats = finish_stats(AiSearchStats {
                iterations: 1,
                determinizations: 0,
                solver_used: SolverKind::ForcedWin,
                elapsed_ms: 0,
                root_top_moves: vec![AiRootMoveEval {
                    action: win_act,
                    visits: 1,
                    mean_value: 1.0,
                }],
            });
            self.last_stats = Some(stats.clone());
            return (win_act, stats);
        }

        // Seed determinization RNG per public view so identical public states reproduce identically
        // and never depend on hidden history length outside AiView.
        let view_hash = hash_ai_view(view);
        self.rng = Xoshiro256PlusPlus::from_seed(self.config.seed ^ view_hash);

        // 2. Construct Bayesian Belief Model solely from public events & my_hand
        let mut belief =
            BeliefModel::from_view(view, &self.config.params, self.config.use_belief_inference);

        self.profile.apply(&mut belief,self.config.style);
        // 3. Exact Hybrid Endgame Solver trigger
        let total_remaining: u8 = view.public.hand_counts.iter().sum();
        let active_opps = (0..4usize)
            .filter(|&s| s != view.viewer.index() && view.public.hand_counts[s] > 0)
            .count();
        let max_cards = view.public.hand_counts.iter().copied().max().unwrap_or(0);
        let _ = max_cards;

        if self.config.use_endgame_solver
            && (total_remaining <= self.config.endgame_card_threshold.min(12)
                || active_opps == 1
                || (active_opps == 2 && total_remaining <= 14))
        {
            if let Some((act, stats)) = solve_root_endgame(
                view,
                &belief,
                &mut self.solver,
                self.config.endgame_determinizations,
                &mut self.rng,
            ) {
                let stats = finish_stats(stats);
                self.last_stats = Some(stats.clone());
                return (act, stats);
            }
        }

        // 4. Availability-Adjusted PUCT SO-ISMCTS
        let (act, stats) = self.run_so_ismcts(view, &belief);
        let stats = finish_stats(stats);
        self.last_stats = Some(stats.clone());
        (act, stats)
    }

    fn run_so_ismcts(&mut self, view: &AiView, belief: &BeliefModel) -> (Action, AiSearchStats) {
        let viewer = view.viewer.index() as u8;
        let unseen_root = FULL_DECK_MASK & !view.my_hand.0 & !view.public.played_cards_mask.0;
        let params = &self.config.params;

        // Canonicalize root legal actions (zero optimality loss)
        let mut raw_root = MoveList::new();
        tienlen_core::legal_moves_into_from_view(
            view.viewer,
            view.my_hand,
            &view.public,
            &mut raw_root,
        );
        let mut canon_root = MoveList::new();
        let must_3s = view.public.config.must_play_3_spades_first_game
            && view.public.is_first_game
            && view.public.played_cards_mask.is_empty()
            && view.public.current_trick.is_none();
        collapse_canonical_moves(
            &raw_root,
            view.my_hand,
            unseen_root,
            must_3s,
            view.public.config.forbid_ending_with_2,
            &mut canon_root,
        );

        let threat = TableSignals::estimate(view, belief, &mut self.rng.clone(), self.modules & 2 != 0);
        if self.modules & 1 != 0 { threat::prune_dominated_moves(view,&mut canon_root,&threat); }
        if canon_root.len() == 1 {
            let act = canon_root.as_slice()[0].to_action();
            return (
                act,
                AiSearchStats {
                    iterations: 1,
                    determinizations: 1,
                    solver_used: SolverKind::Ismcts,
                    elapsed_ms: 0,
                    root_top_moves: vec![AiRootMoveEval {
                        action: act,
                        visits: 1,
                        mean_value: 0.0,
                    }],
                },
            );
        }

        let iters = self.config.iterations.max(16);
        let iters = if threat.active && self.modules & 2 != 0 { iters + iters*2/5 } else { iters };
        let mut nodes = Vec::with_capacity((iters as usize).min(4096) + 64);
        nodes.push(TreeNode::default());

        let root_scores_delta = view.public.public_scores_delta;
        let mut path: Vec<(usize, usize)> = Vec::with_capacity(32);
        let mut scratch_raw = MoveList::new();
        let mut scratch_canon = MoveList::new();
        let mut scratch_rollout = MoveList::new();

        // Compute root action priors ONCE (all root canonical actions depend solely on public & viewer!).
        let root_cand_len = canon_root.len().min(64);
        let mut root_candidates = [(PackedMove(0), None); 64];
        for (i, &pm) in canon_root.as_slice()[..root_cand_len].iter().enumerate() {
            root_candidates[i] = (pm, None);
        }
        let sampled_for_prior = belief.sample_determinization(&mut self.rng);
        let root_sim_for_prior = SimState::from_view(view, sampled_for_prior);
        let mut root_priors = compute_action_priors(
            &root_sim_for_prior,
            &root_sim_for_prior,
            viewer,
            &root_candidates[..root_cand_len],
            params,
            true,
        );

        threat::adjust(self.profile,self.modules,view,&threat,self.config.style,&root_candidates[..root_cand_len],&mut root_priors);
        let mut completed=0;
        for _iter in 0..iters {
            if _iter>0 && self.solver.expired.is_some_and(|f|f()) {break;}
            completed+=1;
            let sampled = belief.sample_determinization(&mut self.rng);
            let mut sim = SimState::from_view(view, sampled);

            path.clear();
            let mut node_idx = 0usize;
            let mut depth = 0usize;

            // Selection + Expansion inside SO-ISMCTS tree
            while !sim.is_terminal() && depth < 32 {
                let sim_before_cw = sim;
                let mut candidates = [(PackedMove(0), None); 64];
                let (cand_len, priors) = if node_idx == 0 {
                    for i in 0..root_cand_len {
                        candidates[i] = root_candidates[i];
                    }
                    (root_cand_len, root_priors)
                } else {
                    let len = collect_tree_candidates(
                        &mut sim,
                        viewer,
                        &mut scratch_raw,
                        &mut scratch_canon,
                        &mut candidates,
                    );
                    if len == 0 {
                        break;
                    }
                    let pr = compute_action_priors(
                        &sim_before_cw,
                        &sim,
                        sim.current_turn,
                        &candidates[..len],
                        params,
                        false,
                    );
                    (len, pr)
                };
                if cand_len == 0 {
                    break;
                }

                let actor = sim.current_turn;

                // Ensure all legal candidates exist as edges in `nodes[node_idx]` and increment `avail`.
                let mut edge_indices = [0usize; 64];
                {
                    let node = &mut nodes[node_idx];
                    for (ci, &(mv, cut_actor)) in candidates[..cand_len].iter().enumerate() {
                        let e_idx = match node
                            .edges
                            .iter()
                            .position(|e| e.mv == mv && e.cut_actor == cut_actor)
                        {
                            Some(idx) => idx,
                            None => {
                                node.edges.push(EdgeStats::new(mv, cut_actor));
                                node.edges.len() - 1
                            }
                        };
                        node.edges[e_idx].avail += 1;
                        edge_indices[ci] = e_idx;
                    }
                    node.visits += 1;
                }

                // Select action via Availability-Adjusted PUCT + First Play Urgency
                let node = &nodes[node_idx];
                let parent_q = if node_idx == 0 {
                    0.0
                } else if let Some(&(p_node, p_edge)) = path.last() {
                    let pe = &nodes[p_node].edges[p_edge];
                    if pe.visits > 0 {
                        pe.total_value[actor as usize] / pe.visits as f64
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                let fpu = parent_q - params.fpu_penalty as f64;
                let c_puct = params.c_puct as f64;

                let mut best_ci = 0usize;
                let mut best_score = f64::NEG_INFINITY;
                let mut expand_new = false;

                for ci in 0..cand_len {
                    let e = &node.edges[edge_indices[ci]];
                    let q = if e.visits > 0 {
                        e.total_value[actor as usize] / e.visits as f64
                    } else {
                        fpu
                    };
                    let u = c_puct
                        * (priors[ci] as f64)
                        * ((e.avail.max(1) as f64).sqrt() / (1.0 + e.visits as f64));
                    let sc = if node_idx == 0 && e.visits == 0 && _iter < iters / 5 {
                        10.0 + u
                    } else { q + u };
                    if sc > best_score {
                        best_score = sc;
                        best_ci = ci;
                        expand_new = e.visits == 0;
                    }
                }

                let chosen_edge_idx = edge_indices[best_ci];
                let (chosen_mv, chosen_cut_actor) = candidates[best_ci];
                path.push((node_idx, chosen_edge_idx));

                if let Some(ca) = chosen_cut_actor {
                    if let Some(c) = chosen_mv.to_combo() {
                        sim = sim_before_cw;
                        sim.apply_out_of_turn_cut(ca, c);
                    }
                } else {
                    sim.step_packed(chosen_mv);
                }

                if expand_new || nodes[node_idx].edges[chosen_edge_idx].child.is_none() {
                    let new_child = nodes.len();
                    nodes.push(TreeNode::default());
                    nodes[node_idx].edges[chosen_edge_idx].child = Some(new_child);
                    break;
                } else {
                    node_idx = nodes[node_idx].edges[chosen_edge_idx].child.unwrap();
                    depth += 1;
                }
            }

            // Guided Rollout + Exact Endgame Cutoff
            let terminal_scores = rollout_to_end(
                &mut sim,
                viewer,
                params,
                &mut self.solver,
                &mut scratch_rollout,
                self.config.style,
                self.modules & 4 != 0,
                &mut self.rng,
            );
            let mut utility =
                compute_zero_sum_utility(&sim, &terminal_scores, &root_scores_delta, params);

            let us = viewer as usize;
            utility[us] += self.config.style.objective(sim.finished_len > 0 && sim.finished_order[0] == viewer,
                sim.public_scores_delta[us] - root_scores_delta[us]);
            // Backpropagate along path
            for &(n_idx, e_idx) in &path {
                let e = &mut nodes[n_idx].edges[e_idx];
                e.visits += 1;
                for p in 0..4 {
                    e.total_value[p] += utility[p];
                }
            }
        }

        // Root final action selection: highest visits, tie-broken by LCB / Q
        let root_edges = &nodes[0].edges;
        if root_edges.is_empty() {
            let act = view.legal_actions[0];
            return (
                act,
                AiSearchStats {
                    iterations: completed,
                    determinizations: completed,
                    solver_used: SolverKind::Ismcts,
                    elapsed_ms: 0,
                    root_top_moves: vec![AiRootMoveEval {
                        action: act,
                        visits: 1,
                        mean_value: 0.0,
                    }],
                },
            );
        }

        let max_visits = root_edges.iter().map(|e| e.visits).max().unwrap_or(1);
        let min_cand_visits = (max_visits / 4).max(1);
        let mut best_edge_idx = 0usize;
        let mut best_final_key = (0u32, f64::NEG_INFINITY);

        for (idx, e) in root_edges.iter().enumerate() {
            if e.visits == 0 {
                continue;
            }
            let q = e.total_value[viewer as usize] / e.visits as f64;
            let lcb = q - 0.06 / (e.visits as f64).sqrt();
            // Combine robust visit count with LCB check when visits are close
            let visit_tier = if e.visits * 10 >= max_visits * 8 {
                max_visits
            } else {
                e.visits
            };
            let key = if e.visits >= min_cand_visits {
                (visit_tier, lcb)
            } else {
                (e.visits, q)
            };
            if key.0 > best_final_key.0
                || (key.0 == best_final_key.0 && key.1 > best_final_key.1)
            {
                best_final_key = key;
                best_edge_idx = idx;
            }
        }

        let chosen_action = root_edges[best_edge_idx].mv.to_action();
        let mut evals: Vec<AiRootMoveEval> = root_edges
            .iter()
            .filter(|e| e.visits > 0)
            .map(|e| AiRootMoveEval {
                action: e.mv.to_action(),
                visits: e.visits,
                mean_value: (e.total_value[viewer as usize] / e.visits as f64) as f32,
            })
            .collect();
        evals.sort_by(|a, b| b.visits.cmp(&a.visits));
        evals.truncate(5);

        (
            chosen_action,
            AiSearchStats {
                iterations: completed,
                determinizations: completed,
                solver_used: SolverKind::Ismcts,
                elapsed_ms: 0,
                root_top_moves: evals,
            },
        )
    }
}

impl AiAgent for MasterAi {
    fn choose_action(&mut self, view: &AiView) -> Action {
        self.choose_action_with_stats(view).0
    }
}

/// Resolves non-viewer silent `CutWindow`s transparently without branching the information-set
/// tree on hidden declines, while still exposing legal opponent `4+-Pairs` cuts alongside normal moves.
fn collect_tree_candidates(
    sim: &mut SimState,
    viewer: u8,
    raw: &mut MoveList,
    canon: &mut MoveList,
    out: &mut [(PackedMove, Option<u8>); 64],
) -> usize {
    let mut len = 0usize;

    // Collect opponent 4+-Pairs cut options if sitting in a non-viewer CutWindow,
    // then silently decline them so `sim` aligns on the canonical `Playing` (or viewer `CutWindow`) state.
    while sim.phase == PublicPhase::CutWindow && sim.current_turn != viewer {
        let cand_seat = sim.current_turn;
        sim.legal_moves_into(raw);
        for &pm in raw.as_slice() {
            if pm.is_play() && len < 64 {
                out[len] = (pm, Some(cand_seat));
                len += 1;
            }
        }
        sim.step_packed(PackedMove::DECLINE_CUT_WINDOW);
    }

    if sim.is_terminal() {
        return len;
    }

    let actor = sim.current_turn;
    sim.legal_moves_into(raw);
    let must_3s = sim.config.must_play_3_spades_first_game
        && sim.is_first_game
        && sim.played_mask == 0
        && !sim.trick_active;
    let unseen = sim.unseen_from(actor);
    collapse_canonical_moves(
        raw,
        CardMask(sim.hands[actor as usize]),
        unseen,
        must_3s,
        sim.config.forbid_ending_with_2,
        canon,
    );

    // Keep up to remaining budget of top canonical moves (if > 64, keep Pass/Decline + best heuristic slice)
    let slice = canon.as_slice();
    let rem_cap = 64 - len;
    if slice.len() <= rem_cap {
        for &pm in slice {
            out[len] = (pm, None);
            len += 1;
        }
    } else {
        // Keep Pass/Decline + lowest/longest plays up to 64
        for &pm in slice {
            if !pm.is_play() && len < 64 {
                out[len] = (pm, None);
                len += 1;
            }
        }
        for &pm in slice {
            if pm.is_play() && len < 64 {
                out[len] = (pm, None);
                len += 1;
            }
        }
    }

    len
}

/// Computes normalized softmax policy priors `P_tilde` over the currently legal moves `candidates`.
fn compute_action_priors(
    sim_before_cw: &SimState,
    sim: &SimState,
    actor: u8,
    candidates: &[(PackedMove, Option<u8>)],
    params: &AiParams,
    use_exact_dp: bool,
) -> [f32; 64] {
    let mut logits = [0.0f32; 64];
    let n = candidates.len();
    if n == 0 {
        return logits;
    }

    let hand_u64 = sim.hands[actor as usize];
    let hand_len = hand_u64.count_ones() as u8;
    let unseen = sim.unseen_from(actor);
    let counts = rank_counts_swar(hand_u64);

    let max_opp = (0..4u8)
        .filter(|&s| s != actor)
        .map(|s| sim.hands[s as usize].count_ones() as u8)
        .max()
        .unwrap_or(0);
    let min_opp = (0..4u8)
        .filter(|&s| s != actor && sim.hands[s as usize] != 0)
        .map(|s| sim.hands[s as usize].count_ones() as u8)
        .min()
        .unwrap_or(13);
    let max_non_passed = (0..4u8)
        .filter(|&s| s != actor && (sim.trick_passed_mask & (1u8 << s)) == 0)
        .map(|s| sim.hands[s as usize].count_ones() as u8)
        .max()
        .unwrap_or(0);

    let base_eff = if use_exact_dp && hand_len <= 13 {
        analyze_hand(
            CardMask(hand_u64),
            unseen,
            max_opp,
            max_non_passed,
            &sim.config,
        )
        .effective_turns_x100 as f32
            / 100.0
    } else {
        hand_len as f32
    };

    let mut max_logit = f32::NEG_INFINITY;
    for (i, &(mv, cut_actor)) in candidates.iter().enumerate() {
        let act_sim = if cut_actor.is_some() { sim_before_cw } else { sim };
        let act_seat = cut_actor.unwrap_or(actor);
        let seat_hand = act_sim.hands[act_seat as usize];
        let seat_len = seat_hand.count_ones() as u8;

        let logit = if !mv.is_play() {
            if mv.is_decline_cut() {
                let leader_cards = sim.hands[sim.trick_last_player as usize].count_ones() as u8;
                let pen = sim
                    .pending_cut
                    .map_or(0, |pc| pc.accumulated_penalty)
                    + cut_value(sim.trick_combo, &sim.config.penalties);
                if leader_cards <= 3 || pen >= 9 {
                    -2.5 * params.cut_ev_threshold
                } else {
                    0.4 * params.bomb_trap_bias
                }
            } else {
                // Pass on trick
                if !sim.trick_active {
                    -5.0
                } else {
                    let leader_cards = sim.hands[sim.trick_last_player as usize].count_ones() as u8;
                    let urgent = if leader_cards <= 2 {
                        -3.2 * params.urgency_block_gain
                    } else if leader_cards <= 4 {
                        -1.1 * params.urgency_block_gain
                    } else {
                        params.pass_sandbag_bias
                    };
                    urgent - 0.15 * params.cong_fear_weight * f32::from(hand_len == 13)
                }
            }
        } else if let Some(combo) = mv.to_combo() {
            if combo.mask.0 == seat_hand {
                20.0
            } else {
                let rem_u64 = seat_hand & !combo.mask.0;
                let is_two = (combo.mask.0 & TWOS_MASK) != 0;
                let is_bomb = combo.is_bomb();
                let boss = is_strict_boss(
                    combo,
                    if cut_actor.is_some() {
                        act_sim.unseen_from(act_seat)
                    } else {
                        unseen
                    },
                    max_opp,
                    max_non_passed,
                    act_sim.config.four_pairs_no_turn_needed,
                    act_sim.trick_active,
                );

                let mut s = 0.0f32;
                let len = combo.len() as f32;

                if !act_sim.trick_active && cut_actor.is_none() {
                    // Free lead heuristics
                    s += params.shed_length_bias * (len - 1.0) * 0.45;
                    if boss && rem_u64 != 0 {
                        // Save Boss control if non-boss plays exist unless low cards / Tempo
                        s += 0.35 * params.boss_control_bonus - 0.45 * params.two_preservation * f32::from(is_two);
                    }
                    if is_bomb && seat_len > combo.len() + 2 {
                        s -= 1.25 * params.bomb_trap_bias;
                    }
                    // Prefer shedding low-rank junk first on free leads
                    let norm_r = rank_of(combo.high_card) as f32 / 12.0;
                    s -= norm_r * (0.85 + 0.35 * params.two_preservation * f32::from(is_two));
                } else {
                    // Trick response or Cut
                    let cut = is_cut(combo, Some(act_sim.trick_combo));
                    if cut {
                        let gain = cut_value(act_sim.trick_combo, &act_sim.config.penalties) as f32;
                        s += (gain / 6.0) * params.cut_ev_threshold - 0.45 * params.bomb_trap_bias;
                        if min_opp <= 3 {
                            s += 1.2 * params.urgency_block_gain;
                        }
                    } else {
                        // Prefer minimal winning rank
                        let norm_r = rank_of(combo.high_card) as f32 / 12.0;
                        s += 0.8 - 1.15 * norm_r;
                        if is_two && min_opp >= 5 {
                            s -= 0.75 * params.two_preservation;
                        }
                    }
                    if boss {
                        s += 0.50 * params.boss_control_bonus;
                    }
                    let leader_cards = act_sim.hands[act_sim.trick_last_player as usize].count_ones() as u8;
                    if leader_cards <= 3 {
                        s += 0.90 * params.urgency_block_gain;
                    }
                }

                // Meld break penalty
                if cut_actor.is_none() {
                    let r = rank_of(combo.high_card);
                    let r_cnt = ((counts >> (r * 4)) & 0xF) as u8;
                    match combo.kind {
                        ComboKind::Single if r_cnt >= 2 => {
                            s -= 0.55 * params.meld_preserve_w_compat();
                        }
                        ComboKind::Pair if r_cnt >= 3 => {
                            s -= 0.45 * params.meld_preserve_w_compat();
                        }
                        ComboKind::Triple if r_cnt == 4 => {
                            s -= 1.10 * params.meld_preserve_w_compat();
                        }
                        _ => {}
                    }

                    // Effective turns change (exact DP only at root where priors are cached!)
                    if use_exact_dp && seat_len <= 13 && rem_u64 != 0 {
                        let rem_eff = analyze_hand(
                            CardMask(rem_u64),
                            unseen,
                            max_opp,
                            max_opp,
                            &sim.config,
                        )
                        .effective_turns_x100 as f32
                            / 100.0;
                        let turn_gain = base_eff - rem_eff;
                        if !act_sim.trick_active && !boss {
                            // Prefer unloading losers while retaining re-entry.
                            s += 0.45 * (turn_gain - 0.5).clamp(-2.0, 1.0);
                        }
                        s += params.eff_turn_weight * turn_gain * 0.70;
                    }
                }

                // Risk awareness: avoid holding 2s/bombs too late when opp is close to winning
                if min_opp <= 3 && (is_two || is_bomb) {
                    s += 0.65 * params.thoi_risk_weight;
                }
                if hand_len == 13 {
                    s += 0.40 * params.cong_fear_weight;
                }

                s
            }
        } else {
            0.0
        };

        logits[i] = logit;
        if logit > max_logit {
            max_logit = logit;
        }
    }

    let temp = params.prior_temp.max(0.25);
    let mut sum = 0.0f32;
    for i in 0..n {
        let p = ((logits[i] - max_logit) / temp).clamp(-15.0, 0.0).exp();
        logits[i] = p;
        sum += p;
    }
    if sum > 0.0 {
        let inv = 1.0 / sum;
        for v in &mut logits[..n] {
            *v *= inv;
        }
    } else {
        let u = 1.0 / n as f32;
        for v in &mut logits[..n] {
            *v = u;
        }
    }
    logits
}

impl AiParams {
    #[inline]
    fn meld_preserve_w_compat(&self) -> f32 {
        self.split_penalty
    }
}

/// Guided rollout policy with exact EndgameSolver cutoff at `total_remaining <= 12`.
fn rollout_to_end(
    sim: &mut SimState,
    viewer: u8,
    params: &AiParams,
    solver: &mut EndgameSolver,
    moves: &mut MoveList,
    style: BotArchetype,
    table: bool,
    rng: &mut Xoshiro256PlusPlus,
) -> [i32; 4] {
    let mut plies = 0usize;

    while !sim.is_terminal() && plies < 180 {
        let rem_cards = sim.total_remaining_cards();
        if rem_cards <= 8 || (sim.active_count() <= 2 && rem_cards <= 11) {
            if let Some(exact) = solver.solve_leaf_scores(sim, viewer, 2_000) {
                return exact;
            }
        }

        // Occasional realistic out-of-turn 4-Pairs interrupt during rollouts
        let mut did_interrupt = false;
        if sim.config.four_pairs_no_turn_needed
            && sim.phase == PublicPhase::Playing
            && sim.trick_active
            && (sim.trick_combo.kind == ComboKind::Single && rank_of(sim.trick_combo.high_card) == 12
                || sim.trick_combo.kind == ComboKind::Pair && rank_of(sim.trick_combo.high_card) == 12
                || sim.trick_combo.is_bomb())
        {
            let leader_cards = sim.hands[sim.trick_last_player as usize].count_ones() as u8;
            if leader_cards <= 4 || sim.pending_cut.is_some() {
                for s in 0..4u8 {
                    if s != sim.trick_last_player && s != sim.current_turn && sim.is_active(s) {
                        if tienlen_core::has_cutting_four_plus_pairs(
                            CardMask(sim.hands[s as usize]),
                            sim.trick_combo,
                        ) && next_unit_f64(rng) < 0.75
                        {
                            let ctx = tienlen_core::MoveGenContext {
                                hand: CardMask(sim.hands[s as usize]),
                                prev_combo: Some(sim.trick_combo),
                                must_include_3_spades: false,
                                forbid_ending_with_2: sim.config.forbid_ending_with_2,
                                allow_pass_when_stuck: false,
                                is_cut_window_only: false,
                                bypass_pass_lock_4_pairs_only: true,
                            };
                            tienlen_core::generate_legal_moves_into(&ctx, moves);
                            if let Some(c) = moves.as_slice().first().and_then(|pm| pm.to_combo()) {
                                sim.apply_out_of_turn_cut(s, c);
                                did_interrupt = true;
                                break;
                            }
                        }
                    }
                }
            }
        }
        if did_interrupt {
            plies += 1;
            continue;
        }

        sim.legal_moves_into(moves);
        let slice = moves.as_slice();
        if slice.is_empty() {
            break;
        }
        if slice.len() == 1 {
            sim.step_packed(slice[0]);
            plies += 1;
            continue;
        }

        let actor = sim.current_turn;
        let hand = sim.hands[actor as usize];

        // Immediate winning play check
        let mut chosen = slice[0];
        let mut found_win = false;
        for &pm in slice {
            if pm.is_play() && pm.mask().0 == hand {
                chosen = pm;
                found_win = true;
                break;
            }
        }

        if !found_win {
            if sim.phase == PublicPhase::CutWindow {
                let leader_cards = sim.hands[sim.trick_last_player as usize].count_ones() as u8;
                let cut_val = cut_value(sim.trick_combo, &sim.config.penalties)
                    + sim.pending_cut.map_or(0, |pc| pc.accumulated_penalty);
                let do_cut = leader_cards <= 4
                    || cut_val >= 6
                    || (hand.count_ones() <= 6 && next_unit_f64(rng) < 0.85);
                if do_cut {
                    chosen = slice
                        .iter()
                        .copied()
                        .find(|pm| pm.is_play())
                        .unwrap_or(PackedMove::DECLINE_CUT_WINDOW);
                } else {
                    chosen = PackedMove::DECLINE_CUT_WINDOW;
                }
            } else if next_unit_f64(rng) < 0.12 {
                // Small epsilon exploration in rollouts to prevent deterministic blind spots
                let idx = rng.gen_range_usize(slice.len());
                chosen = slice[idx];
            } else {
                chosen = pick_heuristic_rollout_move(sim, actor, slice, params, style, table);
            }
        }

        sim.step_packed(chosen);
        plies += 1;
    }

    if !sim.is_terminal() {
        // Rare safety fallback if ply cap hit
        return sim.public_scores_delta;
    }
    sim.final_scores
}

pub(crate) fn pick_heuristic_rollout_move(
    sim: &SimState,
    actor: u8,
    slice: &[PackedMove],
    params: &AiParams,
    style: BotArchetype,
    table: bool,
) -> PackedMove {
    let hand = sim.hands[actor as usize];
    let counts = rank_counts_swar(hand);
    let min_opp = (0..4u8)
        .filter(|&s| s != actor && sim.hands[s as usize] != 0)
        .map(|s| sim.hands[s as usize].count_ones() as u8)
        .min()
        .unwrap_or(13);

    let mut best_pm = slice[0];
    let mut best_score = f32::NEG_INFINITY;

    for &pm in slice {
        let sc = if !pm.is_play() {
            if !sim.trick_active {
                -50.0
            } else {
                let leader_cards = sim.hands[sim.trick_last_player as usize].count_ones() as u8;
                if leader_cards <= 2 {
                    -20.0
                } else if leader_cards <= 4 {
                    -4.0
                } else {
                    0.5 + params.pass_sandbag_bias * 0.5
                }
            }
        } else if let Some(c) = pm.to_combo() {
            let is_2 = (c.mask.0 & TWOS_MASK) != 0;
            let r = rank_of(c.high_card);
            let r_cnt = ((counts >> (r * 4)) & 0xF) as u8;
            let split_pen = match c.kind {
                ComboKind::Single if r_cnt >= 2 => 2.5 * params.split_penalty,
                ComboKind::Pair if r_cnt >= 3 => 2.0 * params.split_penalty,
                ComboKind::Triple if r_cnt == 4 => 6.0 * params.split_penalty,
                _ => 0.0,
            };
            if !sim.trick_active {
                let len_bonus = (c.len() as f32 - 1.0) * (1.2 + 0.5 * params.shed_length_bias);
                let bomb_pen = if c.is_bomb() && hand.count_ones() as u8 > c.len() + 2 {
                    6.0 * params.bomb_trap_bias
                } else {
                    0.0
                };
                let two_pen = if is_2 && min_opp >= 4 {
                    4.0 * params.two_preservation
                } else {
                    0.0
                };
                len_bonus - (r as f32 * 0.45) - split_pen - bomb_pen - two_pen
            } else {
                let cut = is_cut(c, Some(sim.trick_combo));
                if cut {
                    let gain = cut_value(sim.trick_combo, &sim.config.penalties) as f32;
                    gain * 0.5 * params.cut_ev_threshold - 1.5 * params.bomb_trap_bias
                } else {
                    let two_pen = if is_2 && min_opp >= 5 {
                        2.5 * params.two_preservation
                    } else {
                        0.0
                    };
                    4.0 - (c.high_card as f32 * 0.12) - split_pen - two_pen
                }
            }
        } else {
            -10.0
        };

        let sc = sc + style.rollout(pm, min_opp > 4)
            + if style == BotArchetype::PredatorEV && min_opp <= 2 && pm.is_play() { 1.0 } else { 0.0 };
        // Do not simulate a low single lead into a one-card finish if a set is available.
        let next = (1..4).map(|d| (actor as usize + d) % 4).find(|&s|sim.hands[s] != 0);
        let sc = if table && !sim.trick_active && next.is_some_and(|s|sim.hands[s].count_ones()==1) {
            sc + if pm.mask().len() > 1 { 5.0 } else { rank_of(pm.high_card()) as f32 * 0.85 }
        } else { sc };
        if sc > best_score {
            best_score = sc;
            best_pm = pm;
        }
    }

    best_pm
}

/// Computes bounded zero-sum terminal utility `U[4]` (`sum == 0`) from incremental root payoff.
fn compute_zero_sum_utility(
    sim: &SimState,
    terminal_scores: &[i32; 4],
    root_scores_delta: &[i32; 4],
    params: &AiParams,
) -> [f64; 4] {
    let s_mode = match sim.config.game_mode {
        GameMode::DemLa => 60.0f64,
        GameMode::NhatNhiBaBet => 24.0f64,
    };
    let lambda = params.win_vs_ev_lambda as f64;

    let mut win_ind = [0.0f64; 4];
    match sim.config.game_mode {
        GameMode::DemLa => {
            if sim.finished_len > 0 {
                let w = sim.finished_order[0] as usize;
                for i in 0..4 {
                    win_ind[i] = if i == w { 1.0 } else { -1.0 / 3.0 };
                }
            }
        }
        GameMode::NhatNhiBaBet => {
            if sim.finished_len >= 3 {
                let ranks_pay = [0.75, 0.25, -0.25, -0.75];
                let mut placed = [false; 4];
                for pos in 0..3 {
                    let p = sim.finished_order[pos] as usize;
                    win_ind[p] = ranks_pay[pos];
                    placed[p] = true;
                }
                for i in 0..4 {
                    if !placed[i] {
                        win_ind[i] = ranks_pay[3];
                    }
                }
            }
        }
    }

    let mut out = [0.0f64; 4];
    for p in 0..4 {
        let delta_r = (terminal_scores[p] - root_scores_delta[p]) as f64;
        let ev_norm = (delta_r / s_mode).clamp(-2.0, 2.0);
        out[p] = (1.0 - lambda) * ev_norm + lambda * win_ind[p];
    }
    out
}

/// Deterministic hash of strictly public observation + viewer's own hand (zero hidden data).
pub fn hash_ai_view(view: &AiView) -> u64 {
    let mut sm = SplitMix64::new(
        view.my_hand.0 ^ ((view.viewer.0 as u64) << 56) ^ view.public.played_cards_mask.0,
    );
    let mut h = sm.next_u64();
    h ^= (view.public.current_turn.0 as u64) << 8;
    h ^= ((view.public.event_history.len() as u64) << 16)
        ^ ((view.public.hand_counts[0] as u64) << 24)
        ^ ((view.public.hand_counts[1] as u64) << 32)
        ^ ((view.public.hand_counts[2] as u64) << 40)
        ^ ((view.public.hand_counts[3] as u64) << 48);
    if let Some(t) = view.public.current_trick {
        h ^= t.combo.mask.0 ^ ((t.passed_mask as u64) << 53) ^ ((t.combo_seq as u64) << 3);
    }
    let mut mixer = SplitMix64::new(h);
    mixer.next_u64()
}

#[allow(dead_code)]
fn _keep_player_id(_p: PlayerId) {}
