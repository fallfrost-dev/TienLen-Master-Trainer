use tienlen_core::{
    rank_of, Action, AiView, CardMask, Combo, PackedMove, PendingCut, PlayerId, PublicPhase,
    SplitMix64, Xoshiro256PlusPlus, FULL_DECK_MASK, TWOS_MASK,
};

use crate::belief::BeliefModel;
use crate::decomp::{collapse_canonical_moves, is_strict_boss};
use crate::params::{AiRootMoveEval, AiSearchStats, SolverKind};
use crate::sim::SimState;

const TT_SIZE: usize = 65_536;
pub const TT_BYTES:usize=TT_SIZE*(std::mem::size_of::<AbTtEntry>()+std::mem::size_of::<MaxNTtEntry>());
const _:()=assert!(TT_BYTES<=16*1024*1024);
const TT_MASK: usize = TT_SIZE - 1;
const INF_SCORE: i32 = 1_000_000;
const MAX_SOLVER_PLY: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TtFlag {
    Empty,
    Exact,
    Lower,
    Upper,
}

#[derive(Clone, Copy, Debug)]
struct AbTtEntry {
    key: u64,
    flag: TtFlag,
    best_move: PackedMove,
    value: i32,
}

impl Default for AbTtEntry {
    fn default() -> Self {
        Self {
            key: 0,
            flag: TtFlag::Empty,
            best_move: PackedMove(0),
            value: 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct MaxNTtEntry {
    key: u64,
    valid: bool,
    best_move: PackedMove,
    values: [i32; 4],
}

impl Default for MaxNTtEntry {
    fn default() -> Self {
        Self {
            key: 0,
            valid: false,
            best_move: PackedMove(0),
            values: [0; 4],
        }
    }
}

struct OrderedMoves {
    items: [(PackedMove, i32); 64],
    len: usize,
}

impl OrderedMoves {
    #[inline]
    fn new() -> Self {
        Self {
            items: [(PackedMove(0), 0); 64],
            len: 0,
        }
    }

    #[inline]
    fn push(&mut self, item: (PackedMove, i32)) {
        if self.len < 64 {
            self.items[self.len] = item;
            self.len += 1;
        }
    }

    #[inline]
    fn as_slice(&self) -> &[(PackedMove, i32)] {
        &self.items[..self.len]
    }

    #[inline]
    fn sort_desc(&mut self) {
        self.items[..self.len].sort_unstable_by(|a, b| b.1.cmp(&a.1));
    }
}

struct ZobristTables {
    card: [[u64; 4]; 52],
    turn: [u64; 4],
    phase: [u64; 3],
    passed: [u64; 16],
    declined: [u64; 16],
    trick_active: [u64; 2],
    trick_last: [u64; 4],
    trick_kind: [u64; 24],
    trick_high: [u64; 52],
    lead_pass: [u64; 4],
    finished_slot: [[u64; 4]; 4],
}

impl ZobristTables {
    fn new() -> Self {
        let mut sm = SplitMix64::new(0x544C_4D4E_5A4F_4252);
        let mut card = [[0u64; 4]; 52];
        for row in &mut card {
            for cell in row {
                *cell = sm.next_u64();
            }
        }
        let mut turn = [0u64; 4];
        for x in &mut turn {
            *x = sm.next_u64();
        }
        let mut phase = [0u64; 3];
        for x in &mut phase {
            *x = sm.next_u64();
        }
        let mut passed = [0u64; 16];
        for x in &mut passed {
            *x = sm.next_u64();
        }
        let mut declined = [0u64; 16];
        for x in &mut declined {
            *x = sm.next_u64();
        }
        let mut trick_active = [0u64; 2];
        for x in &mut trick_active {
            *x = sm.next_u64();
        }
        let mut trick_last = [0u64; 4];
        for x in &mut trick_last {
            *x = sm.next_u64();
        }
        let mut trick_kind = [0u64; 24];
        for x in &mut trick_kind {
            *x = sm.next_u64();
        }
        let mut trick_high = [0u64; 52];
        for x in &mut trick_high {
            *x = sm.next_u64();
        }
        let mut lead_pass = [0u64; 4];
        for x in &mut lead_pass {
            *x = sm.next_u64();
        }
        let mut finished_slot = [[0u64; 4]; 4];
        for row in &mut finished_slot {
            for cell in row {
                *cell = sm.next_u64();
            }
        }
        Self {
            card,
            turn,
            phase,
            passed,
            declined,
            trick_active,
            trick_last,
            trick_kind,
            trick_high,
            lead_pass,
            finished_slot,
        }
    }

    fn hash(&self, s: &SimState) -> u64 {
        let mut h = 0u64;
        for seat in 0..4usize {
            let mut m = s.hands[seat];
            while m != 0 {
                let id = m.trailing_zeros() as usize;
                m &= m - 1;
                h ^= self.card[id][seat];
            }
        }
        h ^= self.turn[(s.current_turn & 3) as usize];
        let p_idx = match s.phase {
            PublicPhase::Playing => 0,
            PublicPhase::CutWindow => 1,
            PublicPhase::Terminal => 2,
        };
        h ^= self.phase[p_idx];
        h ^= self.passed[(s.trick_passed_mask & 0xF) as usize];
        h ^= self.declined[(s.cut_declined_mask & 0xF) as usize];
        h ^= self.lead_pass[(s.consecutive_lead_passes & 3) as usize];

        if s.trick_active {
            h ^= self.trick_active[1];
            h ^= self.trick_last[(s.trick_last_player & 3) as usize];
            let k_idx = combo_kind_index(s.trick_combo);
            h ^= self.trick_kind[k_idx];
            h ^= self.trick_high[s.trick_combo.high_card as usize];
            if let Some(PendingCut {
                current_victim,
                current_cutter,
                accumulated_penalty,
            }) = s.pending_cut
            {
                let mut mix = ((current_victim.index() as u64) << 34)
                    | ((current_cutter.index() as u64) << 32)
                    | (accumulated_penalty as u32 as u64);
                mix = mix.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                h ^= mix ^ (mix >> 29);
            }
        } else {
            h ^= self.trick_active[0];
        }

        for i in 0..(s.finished_len as usize).min(4) {
            h ^= self.finished_slot[i][(s.finished_order[i] & 3) as usize];
        }

        h
    }
}

#[inline]
fn combo_kind_index(c: Combo) -> usize {
    match c.kind {
        tienlen_core::ComboKind::Single => 0,
        tienlen_core::ComboKind::Pair => 1,
        tienlen_core::ComboKind::Triple => 2,
        tienlen_core::ComboKind::Quad => 3,
        tienlen_core::ComboKind::Straight(len) => 4 + (len as usize).saturating_sub(3).min(9),
        tienlen_core::ComboKind::ConsecutivePairs(k) => 16 + (k as usize).saturating_sub(3).min(3),
    }
}

/// Reusable exact endgame solver holding heap-allocated transposition tables so Web Worker
/// stack memory remains tiny.
pub struct EndgameSolver {
    zobrist: ZobristTables,
    pub(crate) expired: Option<fn()->bool>,
    ab_tt: Box<[AbTtEntry]>,
    maxn_tt: Box<[MaxNTtEntry]>,
    killers: [[PackedMove; 2]; MAX_SOLVER_PLY],
    nodes: u32,
    node_limit: u32,
    aborted: bool,
}

impl Default for EndgameSolver {
    fn default() -> Self {
        Self::new()
    }
}

impl EndgameSolver {
    pub fn new() -> Self {
        Self {
            zobrist: ZobristTables::new(),
            expired:None,
            ab_tt: vec![AbTtEntry::default(); TT_SIZE].into_boxed_slice(),
            maxn_tt: vec![MaxNTtEntry::default(); TT_SIZE].into_boxed_slice(),
            killers: [[PackedMove(0); 2]; MAX_SOLVER_PLY],
            nodes: 0,
            node_limit: 80_000,
            aborted: false,
        }
    }

    pub fn clear_tables(&mut self) {
        for e in &mut self.ab_tt {
            e.flag = TtFlag::Empty;
        }
        for e in &mut self.maxn_tt {
            e.valid = false;
        }
        self.killers = [[PackedMove(0); 2]; MAX_SOLVER_PLY];
    }

    /// Runs exact Paranoid Alpha-Beta on `state` from `viewer`'s perspective.
    /// Returns `(best_move, exact_score_delta_from_state)` if completed within `node_limit`.
    pub fn solve_paranoid(
        &mut self,
        state: &SimState,
        viewer: u8,
        node_limit: u32,
    ) -> Option<(PackedMove, i32)> {
        self.nodes = 0;
        self.node_limit = node_limit;
        self.aborted = false;
        self.killers = [[PackedMove(0); 2]; MAX_SOLVER_PLY];

        let mut best_mv = PackedMove(0);
        let val = self.alphabeta(state, viewer, -INF_SCORE, INF_SCORE, 0, &mut best_mv);
        if self.aborted || best_mv.0 == 0 {
            None
        } else {
            Some((best_mv, val))
        }
    }

    /// Runs exact Zero-Sum MaxN on `state`.
    /// Returns `([scores_delta_from_state; 4], best_move_scores_at_root)` if completed within `node_limit`.
    pub fn solve_maxn(
        &mut self,
        state: &SimState,
        node_limit: u32,
    ) -> Option<(PackedMove, [i32; 4])> {
        self.nodes = 0;
        self.node_limit = node_limit;
        self.aborted = false;
        self.killers = [[PackedMove(0); 2]; MAX_SOLVER_PLY];

        let mut best_mv = PackedMove(0);
        let vals = self.maxn(state, 0, &mut best_mv);
        if self.aborted || best_mv.0 == 0 {
            None
        } else {
            Some((best_mv, vals))
        }
    }

    /// Exact leaf evaluator used inside SO-ISMCTS rollouts when `total_remaining <= 12`.
    pub fn solve_leaf_scores(&mut self, state: &SimState, viewer: u8, node_limit: u32) -> Option<[i32; 4]> {
        if state.is_terminal() {
            return Some(state.final_scores);
        }
        if state.active_count() <= 2 {
            if let Some((_, val)) = self.solve_paranoid(state, viewer, node_limit) {
                // In 2-player zero-sum endgame, `final_scores[viewer] = public_scores_delta[viewer] + val`.
                let mut scores = state.public_scores_delta;
                scores[viewer as usize] += val;
                let other = (0..4u8)
                    .find(|&s| s != viewer && state.is_active(s))
                    .unwrap_or((viewer + 1) & 3);
                scores[other as usize] -= val;
                return Some(scores);
            }
            return None;
        }

        if let Some((_, vals)) = self.solve_maxn(state, node_limit) {
            let mut scores = state.public_scores_delta;
            for i in 0..4 {
                scores[i] += vals[i];
            }
            return Some(scores);
        }
        None
    }

    fn alphabeta(
        &mut self,
        state: &SimState,
        viewer: u8,
        mut alpha: i32,
        mut beta: i32,
        ply: usize,
        out_best: &mut PackedMove,
    ) -> i32 {
        if state.is_terminal() {
            return state.final_scores[viewer as usize] - state.public_scores_delta[viewer as usize];
        }
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes > self.node_limit || ply >= MAX_SOLVER_PLY || (self.nodes % 256 == 0 && self.expired.is_some_and(|f|f())) {
            self.aborted = true;
            return 0;
        }

        let key = self.zobrist.hash(state);
        let idx = (key as usize) & TT_MASK;
        let orig_alpha = alpha;
        let orig_beta = beta;
        let tt_entry = self.ab_tt[idx];
        let mut tt_move = PackedMove(0);
        if tt_entry.flag != TtFlag::Empty && tt_entry.key == key {
            tt_move = tt_entry.best_move;
            match tt_entry.flag {
                TtFlag::Exact => {
                    *out_best = tt_move;
                    return tt_entry.value;
                }
                TtFlag::Lower => alpha = alpha.max(tt_entry.value),
                TtFlag::Upper => beta = beta.min(tt_entry.value),
                TtFlag::Empty => {}
            }
            if alpha >= beta {
                *out_best = tt_move;
                return tt_entry.value;
            }
        }

        let actor = state.current_turn;
        let maximizing = actor == viewer;

        let mut raw_moves = tienlen_core::MoveList::new();
        state.legal_moves_into(&mut raw_moves);
        let mut moves = tienlen_core::MoveList::new();
        let must_3s = state.config.must_play_3_spades_first_game
            && state.is_first_game
            && state.played_mask == 0
            && !state.trick_active;
        let unseen = state.unseen_from(actor);
        collapse_canonical_moves(
            &raw_moves,
            CardMask(state.hands[actor as usize]),
            unseen,
            must_3s,
            state.config.forbid_ending_with_2,
            &mut moves,
        );

        let ordered = self.order_moves(state, actor, unseen, moves.as_slice(), tt_move, ply);
        let mut best_val = if maximizing { -INF_SCORE } else { INF_SCORE };
        let mut best_mv = PackedMove(0);

        for &(mv, _) in ordered.as_slice() {
            let mut next = *state;
            next.step_packed(mv);
            let settled_delta =
                next.public_scores_delta[viewer as usize] - state.public_scores_delta[viewer as usize];
            let mut child_best = PackedMove(0);
            let val = settled_delta
                + self.alphabeta(
                    &next,
                    viewer,
                    alpha - settled_delta,
                    beta - settled_delta,
                    ply + 1,
                    &mut child_best,
                );
            if self.aborted {
                return 0;
            }

            if maximizing {
                if val > best_val {
                    best_val = val;
                    best_mv = mv;
                }
                if best_val > alpha {
                    alpha = best_val;
                }
            } else {
                if val < best_val {
                    best_val = val;
                    best_mv = mv;
                }
                if best_val < beta {
                    beta = best_val;
                }
            }
            if alpha >= beta {
                if ply < MAX_SOLVER_PLY && mv != self.killers[ply][0] {
                    self.killers[ply][1] = self.killers[ply][0];
                    self.killers[ply][0] = mv;
                }
                break;
            }
        }

        let flag = if best_val <= orig_alpha {
            TtFlag::Upper
        } else if best_val >= orig_beta {
            TtFlag::Lower
        } else {
            TtFlag::Exact
        };
        self.ab_tt[idx] = AbTtEntry {
            key,
            flag,
            best_move: best_mv,
            value: best_val,
        };
        *out_best = best_mv;
        best_val
    }

    fn maxn(&mut self, state: &SimState, ply: usize, out_best: &mut PackedMove) -> [i32; 4] {
        if state.is_terminal() {
            let mut d = [0i32; 4];
            for i in 0..4 {
                d[i] = state.final_scores[i] - state.public_scores_delta[i];
            }
            return d;
        }
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes > self.node_limit || ply >= MAX_SOLVER_PLY || (self.nodes % 256 == 0 && self.expired.is_some_and(|f|f())) {
            self.aborted = true;
            return [0; 4];
        }

        let key = self.zobrist.hash(state);
        let idx = (key as usize) & TT_MASK;
        let tt_entry = self.maxn_tt[idx];
        let mut tt_move = PackedMove(0);
        if tt_entry.valid && tt_entry.key == key {
            *out_best = tt_entry.best_move;
            return tt_entry.values;
        }
        if tt_entry.valid {
            tt_move = tt_entry.best_move;
        }

        let actor = state.current_turn;
        let mut raw_moves = tienlen_core::MoveList::new();
        state.legal_moves_into(&mut raw_moves);
        let mut moves = tienlen_core::MoveList::new();
        let must_3s = state.config.must_play_3_spades_first_game
            && state.is_first_game
            && state.played_mask == 0
            && !state.trick_active;
        let unseen = state.unseen_from(actor);
        collapse_canonical_moves(
            &raw_moves,
            CardMask(state.hands[actor as usize]),
            unseen,
            must_3s,
            state.config.forbid_ending_with_2,
            &mut moves,
        );

        let ordered = self.order_moves(state, actor, unseen, moves.as_slice(), tt_move, ply);
        let mut best_vals = [-INF_SCORE; 4];
        let mut best_mv = PackedMove(0);
        let mut has_best = false;
        let upper_bound = max_reachable_score_delta(state, actor);

        for &(mv, _) in ordered.as_slice() {
            let mut next = *state;
            next.step_packed(mv);
            let mut child_best = PackedMove(0);
            let child_vals = self.maxn(&next, ply + 1, &mut child_best);
            if self.aborted {
                return [0; 4];
            }

            let mut total = [0i32; 4];
            for i in 0..4 {
                total[i] =
                    (next.public_scores_delta[i] - state.public_scores_delta[i]) + child_vals[i];
            }

            if !has_best || total[actor as usize] > best_vals[actor as usize] {
                best_vals = total;
                best_mv = mv;
                has_best = true;
                if best_vals[actor as usize] >= upper_bound {
                    break;
                }
            }
        }

        self.maxn_tt[idx] = MaxNTtEntry {
            key,
            valid: true,
            best_move: best_mv,
            values: best_vals,
        };
        *out_best = best_mv;
        best_vals
    }

    fn order_moves(
        &self,
        state: &SimState,
        actor: u8,
        unseen: u64,
        moves: &[PackedMove],
        tt_move: PackedMove,
        ply: usize,
    ) -> OrderedMoves {
        let my_hand = state.hands[actor as usize];
        let max_opp = (0..4u8)
            .filter(|&s| s != actor)
            .map(|s| state.hands[s as usize].count_ones() as u8)
            .max()
            .unwrap_or(0);
        let max_non_passed = (0..4u8)
            .filter(|&s| s != actor && (state.trick_passed_mask & (1u8 << s)) == 0)
            .map(|s| state.hands[s as usize].count_ones() as u8)
            .max()
            .unwrap_or(0);

        let k0 = if ply < MAX_SOLVER_PLY {
            self.killers[ply][0]
        } else {
            PackedMove(0)
        };
        let k1 = if ply < MAX_SOLVER_PLY {
            self.killers[ply][1]
        } else {
            PackedMove(0)
        };

        let mut out = OrderedMoves::new();
        for &pm in moves {
            let sc = if pm == tt_move {
                500_000
            } else if !pm.is_play() {
                -10_000
            } else if pm.mask().0 == my_hand {
                1_000_000
            } else if let Some(c) = pm.to_combo() {
                let boss = is_strict_boss(
                    c,
                    unseen,
                    max_opp,
                    max_non_passed,
                    state.config.four_pairs_no_turn_needed,
                    state.trick_active,
                );
                let killer_bonus = if pm == k0 {
                    100_000
                } else if pm == k1 {
                    80_000
                } else {
                    0
                };
                let boss_bonus = if boss {
                    200_000 + (c.len() as i32) * 100
                } else {
                    0
                };
                let shape_score = if !state.trick_active {
                    (c.len() as i32) * 1000 - (c.high_card as i32)
                } else {
                    1000 - (c.high_card as i32)
                };
                killer_bonus + boss_bonus + shape_score
            } else {
                0
            };
            out.push((pm, sc));
        }

        out.sort_desc();
        out
    }
}

/// Exact zero-sum upper bound on remaining score delta achievable by `actor` from `state`
/// (enables immediate MaxN pruning when a guaranteed maximum win is found).
fn max_reachable_score_delta(state: &SimState, actor: u8) -> i32 {
    let pending = state.pending_cut.map_or(0, |pc| {
        if pc.current_cutter.index() as u8 == actor {
            pc.accumulated_penalty
        } else {
            0
        }
    });
    match state.config.game_mode {
        tienlen_core::GameMode::DemLa => {
            let mut sum = pending;
            for p in 0..4u8 {
                if p == actor || state.hands[p as usize] == 0 {
                    continue;
                }
                let h = CardMask(state.hands[p as usize]);
                let cnt = h.len() as i32;
                let base = if cnt == 13 { 26 } else { cnt };
                sum += base + tienlen_core::thoi_penalty(h, &state.config.penalties);
            }
            sum
        }
        tienlen_core::GameMode::NhatNhiBaBet => {
            let mut max_opp_pen = 0i32;
            for p in 0..4u8 {
                if p == actor || state.hands[p as usize] == 0 {
                    continue;
                }
                let h = CardMask(state.hands[p as usize]);
                let base = if h.len() == 13 { 12 } else { 6 };
                max_opp_pen =
                    max_opp_pen.max(base + tienlen_core::thoi_penalty(h, &state.config.penalties));
            }
            pending + max_opp_pen
        }
    }
}

/// Root Hybrid Endgame Solver across `num_dets` Gibbs-sampled worlds:
/// 1. Pass 1: Paranoid Alpha-Beta checks if any legal action guarantees positive worst-case EV.
/// 2. Pass 2 (when `active_opps >= 2`): Zero-Sum MaxN evaluates realistic multi-player EV across worlds.
/// If any move wins 100% of worlds under Paranoid collusion (`> 0`), restricts selection to safe moves.
pub fn solve_root_endgame(
    view: &AiView,
    belief: &BeliefModel,
    solver: &mut EndgameSolver,
    num_dets: u32,
    rng: &mut Xoshiro256PlusPlus,
) -> Option<(Action, AiSearchStats)> {
    let viewer = view.viewer.index() as u8;
    let unseen_mask = FULL_DECK_MASK & !view.my_hand.0 & !view.public.played_cards_mask.0;
    let active_opps = (0..4usize)
        .filter(|&s| s != viewer as usize && view.public.hand_counts[s] > 0)
        .count();

    let det_count = if active_opps <= 1 { 1 } else { num_dets.max(1) };

    // Canonicalize root moves once to evaluate identical representatives without redundant work.
    let mut raw_root = tienlen_core::MoveList::new();
    tienlen_core::legal_moves_into_from_view(view.viewer, view.my_hand, &view.public, &mut raw_root);
    let mut canon_root = tienlen_core::MoveList::new();
    let must_3s = view.public.config.must_play_3_spades_first_game
        && view.public.is_first_game
        && view.public.played_cards_mask.is_empty()
        && view.public.current_trick.is_none();
    collapse_canonical_moves(
        &raw_root,
        view.my_hand,
        unseen_mask,
        must_3s,
        view.public.config.forbid_ending_with_2,
        &mut canon_root,
    );
    let root_moves = canon_root.as_slice();
    if root_moves.is_empty() {
        return None;
    }

    let mut sum_paranoid = vec![0i64; root_moves.len()];
    let mut sum_maxn = vec![0i64; root_moves.len()];
    let mut min_paranoid = vec![i32::MAX; root_moves.len()];
    let mut solved_dets = 0u32;
    let mut used_maxn = false;

    for _ in 0..det_count {
        if solver.expired.is_some_and(|f|f()) {return None;}
        let sampled = belief.sample_determinization(rng);
        let root_state = SimState::from_view(view, sampled);

        // Evaluate each root canonical action on this determinized world!
        let mut world_ok = true;
        let mut world_p = vec![0i32; root_moves.len()];
        let mut world_m = vec![0i32; root_moves.len()];
        let mut any_positive_paranoid = false;

        solver.clear_tables();
        for (idx, &pm) in root_moves.iter().enumerate() {
            let mut next = root_state;
            next.step_packed(pm);
            let settled_delta = next.public_scores_delta[viewer as usize]
                - root_state.public_scores_delta[viewer as usize];
            let val = if let Some((_, v)) = solver.solve_paranoid(&next, viewer, 80_000) {
                settled_delta + v
            } else {
                world_ok = false;
                break;
            };
            world_p[idx] = val;
            if val > 0 {
                any_positive_paranoid = true;
            }
        }

        if !world_ok {
            return None;
        }

        // In 3/4-player endgames <= 11 total cards, also run MaxN for realistic non-collusive EV.
        let total_rem: u8 = view.public.hand_counts.iter().sum();
        if active_opps >= 2 && total_rem <= 11 && (!any_positive_paranoid || root_moves.len() <= 12) {
            let mut maxn_ok = true;
            for (idx, &pm) in root_moves.iter().enumerate() {
                let mut next = root_state;
                next.step_packed(pm);
                let settled_delta = next.public_scores_delta[viewer as usize]
                    - root_state.public_scores_delta[viewer as usize];
                if let Some((_, vals)) = solver.solve_maxn(&next, 18_000) {
                    world_m[idx] = settled_delta + vals[viewer as usize];
                } else {
                    maxn_ok = false;
                    break;
                }
            }
            if maxn_ok {
                used_maxn = true;
            } else {
                world_m.copy_from_slice(&world_p);
            }
        } else {
            world_m.copy_from_slice(&world_p);
        }

        for i in 0..root_moves.len() {
            sum_paranoid[i] += world_p[i] as i64;
            sum_maxn[i] += world_m[i] as i64;
            if world_p[i] < min_paranoid[i] {
                min_paranoid[i] = world_p[i];
            }
        }
        solved_dets += 1;
    }

    if solved_dets == 0 {
        return None;
    }

    // Prefer moves that preserve a guaranteed worst-case positive Paranoid score if one exists.
    let any_guaranteed_pos = min_paranoid.iter().any(|&v| v > 0);
    let mut evals: Vec<AiRootMoveEval> = root_moves
        .iter()
        .enumerate()
        .map(|(i, &pm)| {
            let base = if used_maxn {
                sum_maxn[i] as f32 / solved_dets as f32
            } else {
                sum_paranoid[i] as f32 / solved_dets as f32
            };
            AiRootMoveEval {
                action: pm.to_action(),
                visits: solved_dets,
                mean_value: base,
            }
        })
        .collect();

    let mut best_idx = 0usize;
    let mut best_key = (i32::MIN, i64::MIN, i64::MIN);
    for i in 0..root_moves.len() {
        let safe_tier = if any_guaranteed_pos && min_paranoid[i] > 0 {
            1
        } else {
            0
        };
        let primary = if used_maxn {
            sum_maxn[i]
        } else {
            sum_paranoid[i]
        };
        let secondary = sum_paranoid[i];
        let key = (safe_tier, primary, secondary);
        if key > best_key {
            best_key = key;
            best_idx = i;
        }
    }

    evals.sort_by(|a, b| {
        b.mean_value
            .partial_cmp(&a.mean_value)
            .unwrap_or(core::cmp::Ordering::Equal)
    });
    evals.truncate(5);

    let chosen = root_moves[best_idx].to_action();
    let solver_used = if used_maxn && active_opps >= 2 {
        SolverKind::EndgameMaxN
    } else {
        SolverKind::EndgameAlphaBeta
    };

    Some((
        chosen,
        AiSearchStats {
            iterations: solved_dets,
            determinizations: solved_dets,
            solver_used,
            elapsed_ms: 0,
            root_top_moves: evals,
        },
    ))
}

/// Guard checking whether a play is a rank-2 singleton (for style/heuristic convenience).
#[inline]
pub fn is_rank_two_combo(c: Combo) -> bool {
    rank_of(c.high_card) == 12 || (c.mask.0 & TWOS_MASK) != 0
}

#[allow(dead_code)]
fn _unused_player_id_check(_p: PlayerId) {}
