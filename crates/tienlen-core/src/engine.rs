use crate::cards::{
    deal_hands, CardMask, PlayerId, FULL_DECK_MASK, THREE_SPADES_BIT, TWOS_MASK,
};
use crate::combo::{
    beats_or_cuts, cut_value, detect_toi_trang, generate_legal_moves_into,
    has_cutting_four_plus_pairs, is_cut, is_cuttable_by_four_pairs, thoi_penalty, Action, Combo,
    ComboKind, MoveGenContext, MoveList, ToiTrangKind,
};
use crate::rules::{GameMode, RuleConfig};

/// Active chained-cut liability within the current trick (`RULES_SPEC.md` §4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PendingCut {
    pub current_victim: PlayerId,
    pub current_cutter: PlayerId,
    pub accumulated_penalty: i32,
}

/// Publicly visible game phase (`CutWindow` is exposed ONLY to the queried candidate).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PublicPhase {
    Playing,
    CutWindow,
    Terminal,
}

/// Public state of the ongoing trick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PublicTrickState {
    pub combo: Combo,
    pub last_player: PlayerId,
    /// 4-bit mask of seats that publicly passed in this trick.
    pub passed_mask: u8,
    pub pending_cut: Option<PendingCut>,
    pub combo_seq: u16,
}

/// Strictly public table events (never includes silent `DeclineCutWindow` checks).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PublicEvent {
    ComboPlayed {
        player: PlayerId,
        combo: Combo,
        is_cut: bool,
    },
    Passed {
        player: PlayerId,
    },
    CutSettled {
        victim: PlayerId,
        cutter: PlayerId,
        amount: i32,
    },
    TrickWon {
        trick_winner: PlayerId,
        next_leader: PlayerId,
    },
    PlayerFinished {
        player: PlayerId,
        placement: u8,
    },
    ToiTrangWon {
        winner: PlayerId,
        kind: ToiTrangKind,
        revealed_hand: CardMask,
    },
}

/// Shared public state observable identically by all 4 players.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PublicObservation {
    pub config: RuleConfig,
    pub is_first_game: bool,
    pub starting_player: PlayerId,
    pub current_turn: PlayerId,
    pub phase: PublicPhase,
    pub hand_counts: [u8; 4],
    pub finished_order: Vec<PlayerId>,
    pub played_cards_mask: CardMask,
    pub current_trick: Option<PublicTrickState>,
    pub public_scores_delta: [i32; 4],
    pub event_history: Vec<PublicEvent>,
}

/// Anti-cheat AI decision boundary: contains ZERO opponent private card data.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AiView {
    pub viewer: PlayerId,
    pub my_hand: CardMask,
    pub public: PublicObservation,
    pub legal_actions: Vec<Action>,
}

/// Trait implemented by all AI players; strictly restricted to `&AiView`.
pub trait AiAgent {
    fn choose_action(&mut self, view: &AiView) -> Action;
}

/// Validation / state-transition error returned by engine methods.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MoveError {
    GameAlreadyTerminal,
    WrongPhase,
    InvalidCombo,
    CardsNotInHand,
    MustPlayThreeSpades,
    ForbiddenEndingWithTwo,
    ComboDoesNotBeatTable,
    CannotPassOnFreeLead,
    OutOfTurnCutNotAllowed,
    InvalidCutCombo,
    InvalidDeal,
    InvalidDeterminization,
}

/// Authoritative game state. Private card masks and hidden flags are inaccessible outside `tienlen-core`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameState {
    hands: [CardMask; 4],
    rng_seed: u64,
    cut_declined_mask: u8,
    consecutive_lead_passes: u8,
    cut_window_candidate: Option<PlayerId>,
    public: PublicObservation,
    final_scores: Option<[i32; 4]>,
}

impl GameState {
    /// Deals a deterministic 4-player round from `seed`.
    pub fn new(
        seed: u64,
        config: RuleConfig,
        is_first_game: bool,
        prev_winner: Option<PlayerId>,
    ) -> Self {
        let hands = deal_hands(seed);
        Self::from_hands_internal(hands, seed, config, is_first_game, prev_winner)
    }

    /// Constructs a round from explicit 13-card disjoint hands (useful for tests/replays).
    pub fn from_hands(
        hands: [CardMask; 4],
        seed: u64,
        config: RuleConfig,
        is_first_game: bool,
        prev_winner: Option<PlayerId>,
    ) -> Result<Self, MoveError> {
        let mut union = 0u64;
        for h in hands {
            if h.len() != 13 || (h.0 & !FULL_DECK_MASK) != 0 || (union & h.0) != 0 {
                return Err(MoveError::InvalidDeal);
            }
            union |= h.0;
        }
        if union != FULL_DECK_MASK {
            return Err(MoveError::InvalidDeal);
        }
        Ok(Self::from_hands_internal(
            hands,
            seed,
            config,
            is_first_game,
            prev_winner,
        ))
    }

    fn from_hands_internal(
        hands: [CardMask; 4],
        seed: u64,
        config: RuleConfig,
        is_first_game: bool,
        prev_winner: Option<PlayerId>,
    ) -> Self {
        let starting_player = if config.must_play_3_spades_first_game && is_first_game {
            PlayerId::ALL
                .into_iter()
                .find(|&p| (hands[p.index()].0 & THREE_SPADES_BIT) != 0)
                .unwrap_or(PlayerId(0))
        } else {
            prev_winner.unwrap_or(PlayerId(0))
        };

        let mut public = PublicObservation {
            config,
            is_first_game,
            starting_player,
            current_turn: starting_player,
            phase: PublicPhase::Playing,
            hand_counts: [13, 13, 13, 13],
            finished_order: Vec::with_capacity(4),
            played_cards_mask: CardMask::EMPTY,
            current_trick: None,
            public_scores_delta: [0; 4],
            event_history: Vec::with_capacity(64),
        };

        let mut final_scores = None;

        // Instant-Win ("Tới Trắng") resolution before any play
        if config.enable_toi_trang {
            let mut best: Option<(ToiTrangKind, u8, PlayerId)> = None;
            for p in PlayerId::ALL {
                if let Some(kind) = detect_toi_trang(hands[p.index()], &config, is_first_game) {
                    let dist = p.distance_from(starting_player);
                    let replace = match best {
                        None => true,
                        Some((b_kind, b_dist, _)) => (kind, dist) < (b_kind, b_dist),
                    };
                    if replace {
                        best = Some((kind, dist, p));
                    }
                }
            }
            if let Some((kind, _, winner)) = best {
                public.phase = PublicPhase::Terminal;
                public.current_turn = winner;
                public.finished_order.push(winner);
                public.event_history.push(PublicEvent::ToiTrangWon {
                    winner,
                    kind,
                    revealed_hand: hands[winner.index()],
                });
                let loser_pay = match config.game_mode {
                    GameMode::DemLa => 26,
                    GameMode::NhatNhiBaBet => 12,
                };
                let mut scores = [0i32; 4];
                for p in PlayerId::ALL {
                    if p == winner {
                        scores[p.index()] = loser_pay * 3;
                    } else {
                        scores[p.index()] = -loser_pay;
                    }
                }
                final_scores = Some(scores);
            }
        }

        Self {
            hands,
            rng_seed: seed,
            cut_declined_mask: 0,
            consecutive_lead_passes: 0,
            cut_window_candidate: None,
            public,
            final_scores,
        }
    }

    /// Reconstructs a `GameState` from a public `AiView` and sampled `hands` for AI rollouts.
    pub fn from_view_determinization(
        view: &AiView,
        sampled_hands: [CardMask; 4],
    ) -> Result<Self, MoveError> {
        if sampled_hands[view.viewer.index()] != view.my_hand {
            return Err(MoveError::InvalidDeterminization);
        }
        let mut union = view.public.played_cards_mask.0;
        if (union & !FULL_DECK_MASK) != 0 {
            return Err(MoveError::InvalidDeterminization);
        }
        for i in 0..4 {
            let h = sampled_hands[i];
            if h.len() != view.public.hand_counts[i]
                || (h.0 & !FULL_DECK_MASK) != 0
                || (union & h.0) != 0
            {
                return Err(MoveError::InvalidDeterminization);
            }
            union |= h.0;
        }
        if union != FULL_DECK_MASK {
            return Err(MoveError::InvalidDeterminization);
        }

        let cut_window_candidate = if view.public.phase == PublicPhase::CutWindow {
            Some(view.viewer)
        } else {
            None
        };

        // Mark seats clockwise strictly between `last_player` and `viewer` as already passed in this CutWindow.
        let mut cut_declined_mask = 0u8;
        if view.public.phase == PublicPhase::CutWindow {
            if let Some(trick) = &view.public.current_trick {
                let mut cur = trick.last_player.next();
                while cur != view.viewer {
                    cut_declined_mask |= cur.bit();
                    cur = cur.next();
                }
            }
        }

        let mut consecutive_lead_passes = 0u8;
        if view.public.current_trick.is_none() {
            for ev in view.public.event_history.iter().rev() {
                if matches!(ev, PublicEvent::Passed { .. }) {
                    consecutive_lead_passes = consecutive_lead_passes.saturating_add(1);
                } else {
                    break;
                }
            }
        }

        let mut state = Self {
            hands: sampled_hands,
            rng_seed: 0,
            cut_declined_mask,
            consecutive_lead_passes,
            cut_window_candidate,
            public: view.public.clone(),
            final_scores: None,
        };

        if state.public.phase == PublicPhase::Terminal {
            state.recompute_terminal_scores_from_hands();
        }
        Ok(state)
    }

    #[inline]
    pub fn is_terminal(&self) -> bool {
        self.public.phase == PublicPhase::Terminal
    }

    #[inline]
    pub fn current_turn(&self) -> PlayerId {
        self.public.current_turn
    }

    #[inline]
    pub fn phase(&self) -> PublicPhase {
        self.public.phase
    }

    #[inline]
    pub fn public(&self) -> &PublicObservation {
        &self.public
    }

    #[inline]
    pub fn config(&self) -> &RuleConfig {
        &self.public.config
    }

    #[inline]
    pub fn round_scores(&self) -> Option<[i32; 4]> {
        self.final_scores
    }

    /// Reveals all 4 hands strictly after round termination (`None` while game is active).
    #[inline]
    pub fn reveal_hands_if_terminal(&self) -> Option<[CardMask; 4]> {
        if self.is_terminal() {
            Some(self.hands)
        } else {
            None
        }
    }

    /// Seed accessor is private to `tienlen-core` (anti-cheat).
    #[allow(dead_code)]
    #[inline]
    fn seed(&self) -> u64 {
        self.rng_seed
    }

    #[inline]
    fn is_active(&self, p: PlayerId) -> bool {
        !self.hands[p.index()].is_empty()
    }

    #[inline]
    fn active_mask(&self) -> u8 {
        let mut mask = 0u8;
        for p in PlayerId::ALL {
            if !self.hands[p.index()].is_empty() {
                mask |= p.bit();
            }
        }
        mask
    }

    #[inline]
    fn active_player_count(&self) -> u8 {
        self.active_mask().count_ones() as u8
    }

    fn next_active_clockwise(&self, from: PlayerId) -> PlayerId {
        let mut cur = from.next();
        for _ in 0..4 {
            if self.is_active(cur) {
                return cur;
            }
            cur = cur.next();
        }
        from
    }

    /// Projects a strict zero-leakage `AiView` for `viewer`.
    pub fn ai_view(&self, viewer: PlayerId) -> AiView {
        let mut public = self.public.clone();
        // Conceal CutWindow & candidate from any non-candidate observer.
        if public.phase == PublicPhase::CutWindow && self.cut_window_candidate != Some(viewer) {
            public.phase = PublicPhase::Playing;
            if let Some(trick) = &public.current_trick {
                public.current_turn = trick.last_player;
            }
        }
        let my_hand = self.hands[viewer.index()];
        let legal_actions = legal_actions_from_view(viewer, my_hand, &public);
        AiView {
            viewer,
            my_hand,
            public,
            legal_actions,
        }
    }

    /// Populates `out` with legal `PackedMove`s using ONLY `(viewer, self.hands[viewer], &self.public)`.
    pub fn legal_moves_into(&self, viewer: PlayerId, out: &mut MoveList) {
        let view_pub = if self.public.phase == PublicPhase::CutWindow
            && self.cut_window_candidate != Some(viewer)
        {
            out.clear();
            return;
        } else {
            &self.public
        };
        legal_moves_into_from_view(viewer, self.hands[viewer.index()], view_pub, out);
    }

    pub fn legal_actions(&self, viewer: PlayerId) -> Vec<Action> {
        let mut list = MoveList::new();
        self.legal_moves_into(viewer, &mut list);
        list.as_slice().iter().map(|pm| pm.to_action()).collect()
    }

    /// Returns whether `player` may execute an out-of-turn `4+-Pairs` cut right now.
    pub fn can_cut_out_of_turn(&self, player: PlayerId) -> bool {
        if self.is_terminal() || !self.public.config.four_pairs_no_turn_needed {
            return false;
        }
        if !self.is_active(player) {
            return false;
        }
        match &self.public.current_trick {
            Some(trick) if trick.last_player != player => {
                has_cutting_four_plus_pairs(self.hands[player.index()], trick.combo)
            }
            _ => false,
        }
    }

    /// Executes an out-of-turn `ConsecutivePairs(>= 4)` cut when `four_pairs_no_turn_needed` is enabled.
    pub fn try_out_of_turn_cut(&mut self, player: PlayerId, combo: Combo) -> Result<(), MoveError> {
        if self.is_terminal() {
            return Err(MoveError::GameAlreadyTerminal);
        }
        if !self.public.config.four_pairs_no_turn_needed {
            return Err(MoveError::OutOfTurnCutNotAllowed);
        }
        if !self.is_active(player) {
            return Err(MoveError::OutOfTurnCutNotAllowed);
        }
        let trick_combo = match &self.public.current_trick {
            Some(trick) if trick.last_player != player => trick.combo,
            _ => return Err(MoveError::OutOfTurnCutNotAllowed),
        };
        let validated = Combo::from_mask(combo.mask).ok_or(MoveError::InvalidCombo)?;
        if validated != combo {
            return Err(MoveError::InvalidCombo);
        }
        if !matches!(validated.kind, ComboKind::ConsecutivePairs(k) if k >= 4) {
            return Err(MoveError::InvalidCutCombo);
        }
        if !self.hands[player.index()].contains_mask(validated.mask) {
            return Err(MoveError::CardsNotInHand);
        }
        if !beats_or_cuts(validated, trick_combo) {
            return Err(MoveError::ComboDoesNotBeatTable);
        }

        self.apply_play(player, validated);
        Ok(())
    }

    /// Advances the game state by applying `action` for `current_turn`.
    pub fn step(&mut self, action: Action) -> Result<(), MoveError> {
        if self.is_terminal() {
            return Err(MoveError::GameAlreadyTerminal);
        }
        let p = self.public.current_turn;

        match self.public.phase {
            PublicPhase::Terminal => Err(MoveError::GameAlreadyTerminal),
            PublicPhase::CutWindow => match action {
                Action::DeclineCutWindow => {
                    self.cut_declined_mask |= p.bit();
                    // Strictly silent: zero events pushed to event_history.
                    self.advance_cut_window_or_close();
                    Ok(())
                }
                Action::Play(combo) => {
                    let trick_combo = self
                        .public
                        .current_trick
                        .as_ref()
                        .ok_or(MoveError::WrongPhase)?
                        .combo;
                    let validated = Combo::from_mask(combo.mask).ok_or(MoveError::InvalidCombo)?;
                    if validated != combo {
                        return Err(MoveError::InvalidCombo);
                    }
                    if !matches!(validated.kind, ComboKind::ConsecutivePairs(k) if k >= 4) {
                        return Err(MoveError::InvalidCutCombo);
                    }
                    if !self.hands[p.index()].contains_mask(validated.mask) {
                        return Err(MoveError::CardsNotInHand);
                    }
                    if !beats_or_cuts(validated, trick_combo) {
                        return Err(MoveError::ComboDoesNotBeatTable);
                    }
                    self.apply_play(p, validated);
                    Ok(())
                }
                Action::Pass => Err(MoveError::WrongPhase),
            },
            PublicPhase::Playing => match action {
                Action::DeclineCutWindow => Err(MoveError::WrongPhase),
                Action::Pass => {
                    if let Some(trick) = self.public.current_trick.as_mut() {
                        trick.passed_mask |= p.bit();
                        self.public.event_history.push(PublicEvent::Passed { player: p });
                        self.advance_after_play_or_pass(p);
                        Ok(())
                    } else {
                        // Free-lead pass is ONLY legal when forbid_ending_with_2 traps the leader with a single rank-2 card.
                        let hand = self.hands[p.index()];
                        if self.public.config.forbid_ending_with_2
                            && hand.len() == 1
                            && (hand.0 & TWOS_MASK) != 0
                        {
                            self.public.event_history.push(PublicEvent::Passed { player: p });
                            self.consecutive_lead_passes += 1;
                            if self.consecutive_lead_passes >= self.active_player_count() {
                                self.resolve_stuck_on_twos(p);
                            } else {
                                self.public.current_turn = self.next_active_clockwise(p);
                            }
                            Ok(())
                        } else {
                            Err(MoveError::CannotPassOnFreeLead)
                        }
                    }
                }
                Action::Play(combo) => {
                    let validated = Combo::from_mask(combo.mask).ok_or(MoveError::InvalidCombo)?;
                    if validated != combo {
                        return Err(MoveError::InvalidCombo);
                    }
                    let hand = self.hands[p.index()];
                    if !hand.contains_mask(validated.mask) {
                        return Err(MoveError::CardsNotInHand);
                    }
                    let must_3s = self.public.config.must_play_3_spades_first_game
                        && self.public.is_first_game
                        && self.public.played_cards_mask.is_empty()
                        && self.public.current_trick.is_none();
                    if must_3s && (validated.mask.0 & THREE_SPADES_BIT) == 0 {
                        return Err(MoveError::MustPlayThreeSpades);
                    }
                    if self.public.config.forbid_ending_with_2
                        && validated.mask == hand
                        && (validated.mask.0 & TWOS_MASK) != 0
                    {
                        return Err(MoveError::ForbiddenEndingWithTwo);
                    }
                    if let Some(trick) = &self.public.current_trick {
                        if !beats_or_cuts(validated, trick.combo) {
                            return Err(MoveError::ComboDoesNotBeatTable);
                        }
                    }
                    self.apply_play(p, validated);
                    Ok(())
                }
            },
        }
    }

    fn apply_play(&mut self, p: PlayerId, combo: Combo) {
        let prev_info = self.public.current_trick.map(|t| {
            (
                t.combo,
                t.last_player,
                t.pending_cut,
                t.passed_mask,
                t.combo_seq,
            )
        });
        let prev_combo = prev_info.map(|x| x.0);
        let cut = is_cut(combo, prev_combo);

        self.hands[p.index()] ^= combo.mask;
        self.public.hand_counts[p.index()] = self.hands[p.index()].len();
        self.public.played_cards_mask |= combo.mask;
        self.consecutive_lead_passes = 0;
        self.cut_declined_mask = 0;
        self.cut_window_candidate = None;
        self.public.phase = PublicPhase::Playing;

        self.public.event_history.push(PublicEvent::ComboPlayed {
            player: p,
            combo,
            is_cut: cut,
        });

        let new_pending_cut = if cut {
            let (prev_c, prev_player, old_pc, _, _) = prev_info.unwrap();
            if self.is_active(prev_player) {
                let added = cut_value(prev_c, &self.public.config.penalties);
                if added > 0 || old_pc.is_some() {
                    let acc = old_pc.map_or(0, |pc| pc.accumulated_penalty) + added;
                    Some(PendingCut {
                        current_victim: prev_player,
                        current_cutter: p,
                        accumulated_penalty: acc,
                    })
                } else {
                    None
                }
            } else {
                // Finished player in NhatNhiBaBet cannot be penalized retroactively.
                None
            }
        } else {
            debug_assert!(prev_info.and_then(|x| x.2).is_none());
            None
        };

        self.public.current_trick = Some(PublicTrickState {
            combo,
            last_player: p,
            passed_mask: prev_info.map_or(0, |x| x.3),
            pending_cut: new_pending_cut,
            combo_seq: prev_info.map_or(1, |x| x.4.wrapping_add(1)),
        });

        // Check if `p` just went out
        if self.hands[p.index()].is_empty() {
            let placement = (self.public.finished_order.len() + 1) as u8;
            self.public.finished_order.push(p);
            self.public.event_history.push(PublicEvent::PlayerFinished {
                player: p,
                placement,
            });

            // Settle any pending cut immediately in favor of the finishing cutter so they remain immune.
            if let Some(trick) = self.public.current_trick.as_mut() {
                if let Some(pc) = trick.pending_cut.take() {
                    self.settle_pending_cut(pc);
                }
            }

            let finished_round = match self.public.config.game_mode {
                GameMode::DemLa => true,
                GameMode::NhatNhiBaBet => self.public.finished_order.len() >= 3,
            };
            if finished_round {
                self.finalize_normal_round();
                return;
            }
        }

        self.advance_after_play_or_pass(p);
    }

    fn settle_pending_cut(&mut self, pc: PendingCut) {
        if pc.accumulated_penalty > 0 {
            self.public.public_scores_delta[pc.current_victim.index()] -= pc.accumulated_penalty;
            self.public.public_scores_delta[pc.current_cutter.index()] += pc.accumulated_penalty;
            self.public.event_history.push(PublicEvent::CutSettled {
                victim: pc.current_victim,
                cutter: pc.current_cutter,
                amount: pc.accumulated_penalty,
            });
        }
    }

    fn advance_after_play_or_pass(&mut self, actor: PlayerId) {
        let trick = match self.public.current_trick {
            Some(t) => t,
            None => return,
        };
        let active = self.active_mask();
        let winner = trick.last_player;

        // Next clockwise active non-passed player excluding `winner`.
        let mut cur = actor.next();
        for _ in 0..4 {
            if cur != winner
                && (active & cur.bit()) != 0
                && (trick.passed_mask & cur.bit()) == 0
            {
                self.public.current_turn = cur;
                return;
            }
            cur = cur.next();
        }

        // All other active players passed -> check TrickCloseCutWindow if enabled.
        self.advance_cut_window_or_close();
    }

    fn advance_cut_window_or_close(&mut self) {
        let trick = match self.public.current_trick {
            Some(t) => t,
            None => return,
        };
        if self.public.config.four_pairs_no_turn_needed
            && is_cuttable_by_four_pairs(trick.combo)
        {
            let active = self.active_mask();
            let mut cur = trick.last_player.next();
            for _ in 0..3 {
                if cur != trick.last_player
                    && (active & cur.bit()) != 0
                    && (self.cut_declined_mask & cur.bit()) == 0
                    && has_cutting_four_plus_pairs(self.hands[cur.index()], trick.combo)
                {
                    self.cut_window_candidate = Some(cur);
                    self.public.phase = PublicPhase::CutWindow;
                    self.public.current_turn = cur;
                    return;
                }
                cur = cur.next();
            }
        }
        self.close_trick();
    }

    fn close_trick(&mut self) {
        let mut trick = match self.public.current_trick.take() {
            Some(t) => t,
            None => return,
        };
        if let Some(pc) = trick.pending_cut.take() {
            self.settle_pending_cut(pc);
        }
        let trick_winner = trick.last_player;
        let next_leader = if self.is_active(trick_winner) {
            trick_winner
        } else {
            self.next_active_clockwise(trick_winner)
        };
        self.cut_declined_mask = 0;
        self.cut_window_candidate = None;
        self.consecutive_lead_passes = 0;
        self.public.phase = PublicPhase::Playing;
        self.public.current_turn = next_leader;
        self.public.event_history.push(PublicEvent::TrickWon {
            trick_winner,
            next_leader,
        });
    }

    fn resolve_stuck_on_twos(&mut self, current_actor: PlayerId) {
        let mut active_players: Vec<PlayerId> = PlayerId::ALL
            .into_iter()
            .filter(|&p| self.is_active(p))
            .collect();
        let penalties = self.public.config.penalties;
        active_players.sort_by_key(|&p| {
            let h = self.hands[p.index()];
            (
                thoi_penalty(h, &penalties),
                h.len(),
                if h.is_empty() { 0 } else { h.high_card() },
                p.distance_from(current_actor),
            )
        });

        for p in active_players {
            if self.public.finished_order.len() < 4 && !self.public.finished_order.contains(&p) {
                self.public.finished_order.push(p);
            }
        }
        self.finalize_normal_round();
    }

    fn finalize_normal_round(&mut self) {
        self.public.phase = PublicPhase::Terminal;
        self.cut_window_candidate = None;
        self.public.current_trick = None;
        self.recompute_terminal_scores_from_hands();
    }

    fn recompute_terminal_scores_from_hands(&mut self) {
        let mut scores = self.public.public_scores_delta;
        let penalties = &self.public.config.penalties;

        // If terminal came from ToiTrang, extract winner from ToiTrangWon event.
        if let Some(PublicEvent::ToiTrangWon { winner, .. }) = self.public.event_history.first() {
            let loser_pay = match self.public.config.game_mode {
                GameMode::DemLa => 26,
                GameMode::NhatNhiBaBet => 12,
            };
            let mut s = [0i32; 4];
            for p in PlayerId::ALL {
                s[p.index()] = if p == *winner {
                    loser_pay * 3
                } else {
                    -loser_pay
                };
            }
            self.final_scores = Some(s);
            return;
        }

        match self.public.config.game_mode {
            GameMode::DemLa => {
                if let Some(&winner) = self.public.finished_order.first() {
                    for p in PlayerId::ALL {
                        if p == winner {
                            continue;
                        }
                        let h = self.hands[p.index()];
                        let cnt = h.len() as i32;
                        let base = if cnt == 13 { 26 } else { cnt };
                        let thoi = thoi_penalty(h, penalties);
                        let pay = base + thoi;
                        scores[p.index()] -= pay;
                        scores[winner.index()] += pay;
                    }
                }
            }
            GameMode::NhatNhiBaBet => {
                if self.public.finished_order.len() >= 3 {
                    let first = self.public.finished_order[0];
                    let second = self.public.finished_order[1];
                    let third = self.public.finished_order[2];
                    let fourth = PlayerId::ALL
                        .into_iter()
                        .find(|&p| p != first && p != second && p != third)
                        .unwrap_or(PlayerId(3));

                    let h4 = self.hands[fourth.index()];
                    let nhat_bet = if h4.len() == 13 { 12 } else { 6 };
                    let thoi4 = thoi_penalty(h4, penalties);

                    scores[first.index()] += nhat_bet + thoi4;
                    scores[fourth.index()] -= nhat_bet + thoi4;
                    scores[second.index()] += 3;
                    scores[third.index()] -= 3;
                }
            }
        }
        debug_assert_eq!(scores.iter().sum::<i32>(), 0);
        self.final_scores = Some(scores);
    }
}

/// Computes legal `PackedMove`s purely from `(viewer, my_hand, public)` without any opponent state.
pub fn legal_moves_into_from_view(
    viewer: PlayerId,
    my_hand: CardMask,
    public: &PublicObservation,
    out: &mut MoveList,
) {
    out.clear();
    if public.phase == PublicPhase::Terminal || public.current_turn != viewer || my_hand.is_empty() {
        return;
    }

    match public.phase {
        PublicPhase::Terminal => {}
        PublicPhase::CutWindow => {
            if let Some(trick) = &public.current_trick {
                let ctx = MoveGenContext {
                    hand: my_hand,
                    prev_combo: Some(trick.combo),
                    must_include_3_spades: false,
                    forbid_ending_with_2: public.config.forbid_ending_with_2,
                    allow_pass_when_stuck: false,
                    is_cut_window_only: true,
                    bypass_pass_lock_4_pairs_only: false,
                };
                generate_legal_moves_into(&ctx, out);
            }
        }
        PublicPhase::Playing => {
            if let Some(trick) = &public.current_trick {
                if trick.last_player == viewer {
                    return;
                }
                let passed = (trick.passed_mask & viewer.bit()) != 0;
                if passed {
                    if public.config.four_pairs_no_turn_needed
                        && is_cuttable_by_four_pairs(trick.combo)
                    {
                        let ctx = MoveGenContext {
                            hand: my_hand,
                            prev_combo: Some(trick.combo),
                            must_include_3_spades: false,
                            forbid_ending_with_2: public.config.forbid_ending_with_2,
                            allow_pass_when_stuck: false,
                            is_cut_window_only: false,
                            bypass_pass_lock_4_pairs_only: true,
                        };
                        generate_legal_moves_into(&ctx, out);
                    }
                    return;
                }
            }
            let must_3s = public.config.must_play_3_spades_first_game
                && public.is_first_game
                && public.played_cards_mask.is_empty()
                && public.current_trick.is_none();
            let ctx = MoveGenContext {
                hand: my_hand,
                prev_combo: public.current_trick.as_ref().map(|t| t.combo),
                must_include_3_spades: must_3s,
                forbid_ending_with_2: public.config.forbid_ending_with_2,
                allow_pass_when_stuck: public.config.forbid_ending_with_2
                    && public.current_trick.is_none(),
                is_cut_window_only: false,
                bypass_pass_lock_4_pairs_only: false,
            };
            generate_legal_moves_into(&ctx, out);
        }
    }
}

/// Convenience allocation wrapper around `legal_moves_into_from_view`.
pub fn legal_actions_from_view(
    viewer: PlayerId,
    my_hand: CardMask,
    public: &PublicObservation,
) -> Vec<Action> {
    let mut list = MoveList::new();
    legal_moves_into_from_view(viewer, my_hand, public, &mut list);
    list.as_slice().iter().map(|pm| pm.to_action()).collect()
}
