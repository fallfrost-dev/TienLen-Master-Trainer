use tienlen_core::{
    cut_value, generate_legal_moves_into, has_cutting_four_plus_pairs, high_card, is_cut,
    is_cuttable_by_four_pairs, thoi_penalty, AiView, CardMask, Combo, ComboKind, GameMode,
    MoveGenContext, MoveList, PackedMove, PendingCut, PlayerId, PublicEvent, PublicPhase,
    RuleConfig, NON_TWOS_MASK, TWOS_MASK,
};

/// Zero-allocation `Copy` game state mirrored from `tienlen-core`'s `GameState`
/// for high-throughput SO-ISMCTS rollouts and exact Alpha-Beta / MaxN Endgame Search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimState {
    pub hands: [u64; 4],
    pub played_mask: u64,
    pub config: RuleConfig,
    pub is_first_game: bool,
    pub current_turn: u8,
    pub phase: PublicPhase,
    pub trick_active: bool,
    pub trick_combo: Combo,
    pub trick_last_player: u8,
    pub trick_passed_mask: u8,
    pub pending_cut: Option<PendingCut>,
    pub cut_declined_mask: u8,
    pub consecutive_lead_passes: u8,
    pub finished_order: [u8; 4],
    pub finished_len: u8,
    pub public_scores_delta: [i32; 4],
    pub final_scores: [i32; 4],
}

const DUMMY_COMBO: Combo = Combo {
    kind: ComboKind::Single,
    mask: CardMask::EMPTY,
    high_card: 0,
};

impl SimState {
    /// Initializes a determinized simulation state strictly from public `AiView` + sampled `hands`.
    pub fn from_view(view: &AiView, sampled_hands: [CardMask; 4]) -> Self {
        let mut hands = [0u64; 4];
        for i in 0..4 {
            hands[i] = sampled_hands[i].0;
        }
        let mut finished_order = [0u8; 4];
        let finished_len = view.public.finished_order.len().min(4) as u8;
        for (i, &p) in view.public.finished_order.iter().take(4).enumerate() {
            finished_order[i] = p.index() as u8;
        }

        let (trick_active, trick_combo, trick_last_player, trick_passed_mask, pending_cut) =
            match view.public.current_trick {
                Some(t) => (
                    true,
                    t.combo,
                    t.last_player.index() as u8,
                    t.passed_mask,
                    t.pending_cut,
                ),
                None => (false, DUMMY_COMBO, 0, 0, None),
            };

        let mut cut_declined_mask = 0u8;
        if view.public.phase == PublicPhase::CutWindow && trick_active {
            let mut cur = (trick_last_player + 1) & 3;
            let viewer_idx = view.viewer.index() as u8;
            while cur != viewer_idx {
                cut_declined_mask |= 1u8 << cur;
                cur = (cur + 1) & 3;
            }
        }

        let mut consecutive_lead_passes = 0u8;
        if !trick_active {
            for ev in view.public.event_history.iter().rev() {
                if matches!(ev, PublicEvent::Passed { .. }) {
                    consecutive_lead_passes = consecutive_lead_passes.saturating_add(1);
                } else {
                    break;
                }
            }
        }

        let mut s = Self {
            hands,
            played_mask: view.public.played_cards_mask.0,
            config: view.public.config,
            is_first_game: view.public.is_first_game,
            current_turn: view.public.current_turn.index() as u8,
            phase: view.public.phase,
            trick_active,
            trick_combo,
            trick_last_player,
            trick_passed_mask,
            pending_cut,
            cut_declined_mask,
            consecutive_lead_passes,
            finished_order,
            finished_len,
            public_scores_delta: view.public.public_scores_delta,
            final_scores: [0; 4],
        };

        if s.phase == PublicPhase::Terminal {
            s.recompute_terminal_scores();
        }
        s
    }

    #[inline]
    pub fn is_terminal(&self) -> bool {
        self.phase == PublicPhase::Terminal
    }

    #[inline]
    pub fn is_active(&self, p: u8) -> bool {
        self.hands[p as usize] != 0
    }

    #[inline]
    pub fn active_mask(&self) -> u8 {
        let mut m = 0u8;
        for p in 0..4u8 {
            if self.hands[p as usize] != 0 {
                m |= 1u8 << p;
            }
        }
        m
    }

    #[inline]
    pub fn active_count(&self) -> u8 {
        self.active_mask().count_ones() as u8
    }

    #[inline]
    pub fn total_remaining_cards(&self) -> u8 {
        (self.hands[0].count_ones()
            + self.hands[1].count_ones()
            + self.hands[2].count_ones()
            + self.hands[3].count_ones()) as u8
    }

    #[inline]
    pub fn max_hand_count(&self) -> u8 {
        let a = self.hands[0].count_ones().max(self.hands[1].count_ones());
        let b = self.hands[2].count_ones().max(self.hands[3].count_ones());
        a.max(b) as u8
    }

    #[inline]
    pub fn unseen_from(&self, viewer: u8) -> u64 {
        let mut u = 0u64;
        for s in 0..4u8 {
            if s != viewer {
                u |= self.hands[s as usize];
            }
        }
        u
    }

    fn next_active_clockwise(&self, from: u8) -> u8 {
        let mut cur = (from + 1) & 3;
        for _ in 0..4 {
            if self.is_active(cur) {
                return cur;
            }
            cur = (cur + 1) & 3;
        }
        from
    }

    /// Populates `out` with legal moves for `self.current_turn` (100% matching `tienlen-core`).
    pub fn legal_moves_into(&self, out: &mut MoveList) {
        out.clear();
        if self.phase == PublicPhase::Terminal {
            return;
        }
        let p = self.current_turn;
        let hand = CardMask(self.hands[p as usize]);
        if hand.is_empty() {
            return;
        }

        match self.phase {
            PublicPhase::Terminal => {}
            PublicPhase::CutWindow => {
                if self.trick_active {
                    let ctx = MoveGenContext {
                        hand,
                        prev_combo: Some(self.trick_combo),
                        must_include_3_spades: false,
                        forbid_ending_with_2: self.config.forbid_ending_with_2,
                        allow_pass_when_stuck: false,
                        is_cut_window_only: true,
                        bypass_pass_lock_4_pairs_only: false,
                    };
                    generate_legal_moves_into(&ctx, out);
                }
            }
            PublicPhase::Playing => {
                if self.trick_active {
                    if self.trick_last_player == p {
                        return;
                    }
                    let passed = (self.trick_passed_mask & (1u8 << p)) != 0;
                    if passed {
                        if self.config.four_pairs_no_turn_needed
                            && is_cuttable_by_four_pairs(self.trick_combo)
                        {
                            let ctx = MoveGenContext {
                                hand,
                                prev_combo: Some(self.trick_combo),
                                must_include_3_spades: false,
                                forbid_ending_with_2: self.config.forbid_ending_with_2,
                                allow_pass_when_stuck: false,
                                is_cut_window_only: false,
                                bypass_pass_lock_4_pairs_only: true,
                            };
                            generate_legal_moves_into(&ctx, out);
                        }
                        return;
                    }
                }
                let must_3s = self.config.must_play_3_spades_first_game
                    && self.is_first_game
                    && self.played_mask == 0
                    && !self.trick_active;
                let ctx = MoveGenContext {
                    hand,
                    prev_combo: if self.trick_active {
                        Some(self.trick_combo)
                    } else {
                        None
                    },
                    must_include_3_spades: must_3s,
                    forbid_ending_with_2: self.config.forbid_ending_with_2,
                    allow_pass_when_stuck: self.config.forbid_ending_with_2 && !self.trick_active,
                    is_cut_window_only: false,
                    bypass_pass_lock_4_pairs_only: false,
                };
                generate_legal_moves_into(&ctx, out);
            }
        }
    }

    /// Applies `pm` (assumed legal from `legal_moves_into`) onto `self`.
    pub fn step_packed(&mut self, pm: PackedMove) {
        if self.phase == PublicPhase::Terminal {
            return;
        }
        let p = self.current_turn;
        match self.phase {
            PublicPhase::Terminal => {}
            PublicPhase::CutWindow => {
                if pm.is_decline_cut() {
                    self.cut_declined_mask |= 1u8 << p;
                    self.advance_cut_window_or_close();
                } else if let Some(combo) = pm.to_combo() {
                    self.apply_play(p, combo);
                }
            }
            PublicPhase::Playing => {
                if pm.is_pass() {
                    if self.trick_active {
                        self.trick_passed_mask |= 1u8 << p;
                        self.advance_after_play_or_pass(p);
                    } else {
                        // Stuck-on-2s single-2 free-lead pass
                        self.consecutive_lead_passes += 1;
                        if self.consecutive_lead_passes >= self.active_count() {
                            self.resolve_stuck_on_twos(p);
                        } else {
                            self.current_turn = self.next_active_clockwise(p);
                        }
                    }
                } else if let Some(combo) = pm.to_combo() {
                    self.apply_play(p, combo);
                }
            }
        }
    }

    /// Executes an out-of-turn `ConsecutivePairs(>= 4)` cut for `seat` when legal.
    pub fn apply_out_of_turn_cut(&mut self, seat: u8, combo: Combo) {
        debug_assert!(self.config.four_pairs_no_turn_needed);
        self.apply_play(seat, combo);
    }

    fn apply_play(&mut self, p: u8, combo: Combo) {
        let prev_combo = if self.trick_active {
            Some(self.trick_combo)
        } else {
            None
        };
        let cut = is_cut(combo, prev_combo);

        self.hands[p as usize] ^= combo.mask.0;
        self.played_mask |= combo.mask.0;
        self.consecutive_lead_passes = 0;
        self.cut_declined_mask = 0;
        self.phase = PublicPhase::Playing;

        let new_pending_cut = if cut {
            let prev_player = self.trick_last_player;
            if self.is_active(prev_player) {
                let added = cut_value(self.trick_combo, &self.config.penalties);
                if added > 0 || self.pending_cut.is_some() {
                    let acc = self.pending_cut.map_or(0, |pc| pc.accumulated_penalty) + added;
                    Some(PendingCut {
                        current_victim: PlayerId(prev_player),
                        current_cutter: PlayerId(p),
                        accumulated_penalty: acc,
                    })
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        self.trick_active = true;
        self.trick_combo = combo;
        self.trick_last_player = p;
        // `trick_passed_mask` preserved across same trick (RULES_SPEC §4.4)
        self.pending_cut = new_pending_cut;

        if self.hands[p as usize] == 0 {
            if (self.finished_len as usize) < 4 {
                self.finished_order[self.finished_len as usize] = p;
                self.finished_len += 1;
            }
            if let Some(pc) = self.pending_cut.take() {
                self.settle_pending_cut(pc);
            }
            let done = match self.config.game_mode {
                GameMode::DemLa => true,
                GameMode::NhatNhiBaBet => self.finished_len >= 3,
            };
            if done {
                self.finalize_normal_round();
                return;
            }
        }

        self.advance_after_play_or_pass(p);
    }

    #[inline]
    fn settle_pending_cut(&mut self, pc: PendingCut) {
        if pc.accumulated_penalty > 0 {
            self.public_scores_delta[pc.current_victim.index()] -= pc.accumulated_penalty;
            self.public_scores_delta[pc.current_cutter.index()] += pc.accumulated_penalty;
        }
    }

    fn advance_after_play_or_pass(&mut self, actor: u8) {
        if !self.trick_active {
            return;
        }
        let active = self.active_mask();
        let winner = self.trick_last_player;

        let mut cur = (actor + 1) & 3;
        for _ in 0..4 {
            let bit = 1u8 << cur;
            if cur != winner && (active & bit) != 0 && (self.trick_passed_mask & bit) == 0 {
                self.current_turn = cur;
                return;
            }
            cur = (cur + 1) & 3;
        }

        self.advance_cut_window_or_close();
    }

    fn advance_cut_window_or_close(&mut self) {
        if !self.trick_active {
            return;
        }
        if self.config.four_pairs_no_turn_needed && is_cuttable_by_four_pairs(self.trick_combo) {
            let active = self.active_mask();
            let mut cur = (self.trick_last_player + 1) & 3;
            for _ in 0..3 {
                let bit = 1u8 << cur;
                if cur != self.trick_last_player
                    && (active & bit) != 0
                    && (self.cut_declined_mask & bit) == 0
                    && has_cutting_four_plus_pairs(CardMask(self.hands[cur as usize]), self.trick_combo)
                {
                    self.phase = PublicPhase::CutWindow;
                    self.current_turn = cur;
                    return;
                }
                cur = (cur + 1) & 3;
            }
        }
        self.close_trick();
    }

    fn close_trick(&mut self) {
        if !self.trick_active {
            return;
        }
        if let Some(pc) = self.pending_cut.take() {
            self.settle_pending_cut(pc);
        }
        let winner = self.trick_last_player;
        let next_leader = if self.is_active(winner) {
            winner
        } else {
            self.next_active_clockwise(winner)
        };
        self.trick_active = false;
        self.trick_combo = DUMMY_COMBO;
        self.trick_passed_mask = 0;
        self.cut_declined_mask = 0;
        self.consecutive_lead_passes = 0;
        self.phase = PublicPhase::Playing;
        self.current_turn = next_leader;
    }

    fn resolve_stuck_on_twos(&mut self, current_actor: u8) {
        let mut active = [0u8; 4];
        let mut len = 0usize;
        for p in 0..4u8 {
            if self.is_active(p) {
                active[len] = p;
                len += 1;
            }
        }
        let penalties = self.config.penalties;
        active[..len].sort_by_key(|&p| {
            let h = CardMask(self.hands[p as usize]);
            let dist = (p + 4 - current_actor) & 3;
            (
                thoi_penalty(h, &penalties),
                h.len(),
                if h.is_empty() { 0 } else { high_card(h.0) },
                dist,
            )
        });
        for &p in &active[..len] {
            if (self.finished_len as usize) < 4 {
                let already = (0..self.finished_len as usize).any(|i| self.finished_order[i] == p);
                if !already {
                    self.finished_order[self.finished_len as usize] = p;
                    self.finished_len += 1;
                }
            }
        }
        self.finalize_normal_round();
    }

    fn finalize_normal_round(&mut self) {
        self.phase = PublicPhase::Terminal;
        self.trick_active = false;
        self.recompute_terminal_scores();
    }

    fn recompute_terminal_scores(&mut self) {
        let mut scores = self.public_scores_delta;
        let penalties = &self.config.penalties;

        match self.config.game_mode {
            GameMode::DemLa => {
                if self.finished_len > 0 {
                    let winner = self.finished_order[0];
                    for p in 0..4u8 {
                        if p == winner {
                            continue;
                        }
                        let h = CardMask(self.hands[p as usize]);
                        let cnt = h.len() as i32;
                        let base = if cnt == 13 { 26 } else { cnt };
                        let pay = base + thoi_penalty(h, penalties);
                        scores[p as usize] -= pay;
                        scores[winner as usize] += pay;
                    }
                }
            }
            GameMode::NhatNhiBaBet => {
                if self.finished_len >= 3 {
                    let first = self.finished_order[0];
                    let second = self.finished_order[1];
                    let third = self.finished_order[2];
                    let fourth = (0..4u8)
                        .find(|&p| p != first && p != second && p != third)
                        .unwrap_or(3);
                    let h4 = CardMask(self.hands[fourth as usize]);
                    let nhat_bet = if h4.len() == 13 { 12 } else { 6 };
                    let thoi4 = thoi_penalty(h4, penalties);
                    scores[first as usize] += nhat_bet + thoi4;
                    scores[fourth as usize] -= nhat_bet + thoi4;
                    scores[second as usize] += 3;
                    scores[third as usize] -= 3;
                }
            }
        }
        debug_assert_eq!(scores.iter().sum::<i32>(), 0);
        self.final_scores = scores;
    }
}

/// Checks if `hand` has zero non-2 cards left while `forbid_ending_with_2` traps it.
#[inline]
pub fn is_stuck_only_twos(hand: u64) -> bool {
    (hand & NON_TWOS_MASK) == 0 && (hand & TWOS_MASK) != 0
}
