use tienlen_core::{
    card_id, rank_of, CardMask, Combo, PlayerId, PublicEvent, PublicObservation, PublicPhase,
    SplitMix64, FULL_DECK_MASK, TWOS_MASK,
};

use crate::drills::UserMemoryProfile;
use crate::forensics::MemoryErrorKind;
use crate::ledger::{MemoryLedger, TrickStep};
use crate::levels::{
    MemoryConfig, MemoryLevel, HIGH_TIER_MASK, JACK_TO_TWO_MASK, LOW_TIER_MASK, MID_HIGH_MASK,
};

const PROBE_SALT: u64 = 0x5052_4F42_455F_5341;

/// Observable event window that triggered probe evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TriggerWindow {
    TrickBoundary,
    HighImpactPlay,
    PassWave,
    HumanTurnAnchor,
}

/// All recall & inference probe families.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ProbeKind {
    MissingSuitRecall = 0,
    UnseenCountRecall = 1,
    BombAndCutHistory = 2,
    OwnerAttribution = 3,
    DeadCardInference = 4,
    PassSignalInference = 5,
    CardPresenceSet = 6,
    RelativeOrderPair = 7,
    TrickSequenceReconstruction = 8,
    FinishRecall = 9,
}

impl ProbeKind {
    /// Canonical primary `MemoryErrorKind` associated with this probe family for adaptive weighting.
    #[inline]
    pub const fn primary_error_kind(self) -> MemoryErrorKind {
        match self {
            Self::MissingSuitRecall => MemoryErrorKind::SuitConfusion,
            Self::UnseenCountRecall | Self::CardPresenceSet | Self::DeadCardInference => {
                MemoryErrorKind::PhantomCardRecall
            }
            Self::BombAndCutHistory | Self::OwnerAttribution => {
                MemoryErrorKind::OwnerAttributionError
            }
            Self::PassSignalInference => MemoryErrorKind::PassInferenceBlindness,
            Self::FinishRecall | Self::RelativeOrderPair | Self::TrickSequenceReconstruction => {
                MemoryErrorKind::OrderSequenceError
            }
        }
    }
}

/// Direction of a `MissingSuitRecall` question.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QueryPolarity {
    Unseen,
    Played,
}

/// Concrete typed probe question parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbePayload {
    Tactical {
        code: u8,
        prompt: String,
        options: Vec<String>,
        accepted: Vec<u8>,
        confidence: u8,
    },
    CanBeat { target: Combo },
    PairOdds { rank: u8 },
    FinishPlace { placement: u8 },
    RemainingPlayers,
    MissingSuit {
        rank: u8,
        polarity: QueryPolarity,
    },
    UnseenRankCount {
        rank: u8,
    },
    OpponentCardCount {
        seat: PlayerId,
    },
    BombHistory {
        ask_cutter_seat: bool,
    },
    OwnerAttribution {
        card_id: u8,
    },
    DeadCardQuad {
        rank: u8,
    },
    DeadCardStraight {
        start_rank: u8,
        len: u8,
    },
    DeadCardConsecutivePairs {
        start_rank: u8,
        num_pairs: u8,
    },
    HighestUnseenBoss,
    PassOnCombo {
        trick_index: u16,
        facing_combo: Combo,
    },
    CurrentTrickPassLock {
        trick_index: u16,
    },
    CardPresenceSet {
        cards: [u8; 4],
    },
    RelativeOrderPair {
        card_a: u8,
        card_b: u8,
    },
    TrickSequence {
        trick_index: u16,
        candidate_chips: Vec<TrickStep>,
    },
}

impl ProbePayload {
    #[inline]
    pub const fn kind(&self) -> ProbeKind {
        match self {
            Self::Tactical { .. } | Self::CanBeat { .. } | Self::PairOdds { .. } => ProbeKind::DeadCardInference,
            Self::FinishPlace { .. } | Self::RemainingPlayers => ProbeKind::FinishRecall,
            Self::MissingSuit { .. } => ProbeKind::MissingSuitRecall,
            Self::UnseenRankCount { .. } | Self::OpponentCardCount { .. } => {
                ProbeKind::UnseenCountRecall
            }
            Self::BombHistory { .. } => ProbeKind::BombAndCutHistory,
            Self::OwnerAttribution { .. } => ProbeKind::OwnerAttribution,
            Self::DeadCardQuad { .. }
            | Self::DeadCardStraight { .. }
            | Self::DeadCardConsecutivePairs { .. }
            | Self::HighestUnseenBoss => ProbeKind::DeadCardInference,
            Self::PassOnCombo { .. } | Self::CurrentTrickPassLock { .. } => {
                ProbeKind::PassSignalInference
            }
            Self::CardPresenceSet { .. } => ProbeKind::CardPresenceSet,
            Self::RelativeOrderPair { .. } => ProbeKind::RelativeOrderPair,
            Self::TrickSequence { .. } => ProbeKind::TrickSequenceReconstruction,
        }
    }

    /// Canonical fingerprint to avoid repeating the exact same question inside a single round.
    pub fn fingerprint(&self) -> u64 {
        match *self {
            Self::Tactical { code, ref prompt, .. } => prompt.bytes().fold(code as u64, |h, b|
                h.wrapping_mul(257).wrapping_add(b as u64)),
            Self::CanBeat { target } => (1 << 60) | target.mask.0,
            Self::PairOdds { rank } => (2 << 60) | rank as u64,
            Self::MissingSuit { rank, polarity } => {
                0x0100 | ((rank as u64) << 1) | (matches!(polarity, QueryPolarity::Played) as u64)
            }
            Self::UnseenRankCount { rank } => 0x0200 | (rank as u64),
            Self::OpponentCardCount { seat } => 0x0300 | (seat.0 as u64),
            Self::BombHistory { ask_cutter_seat } => 0x0400 | (ask_cutter_seat as u64),
            Self::OwnerAttribution { card_id } => 0x0500 | (card_id as u64),
            Self::DeadCardQuad { rank } => 0x0600 | (rank as u64),
            Self::DeadCardStraight { start_rank, len } => {
                0x0700 | ((start_rank as u64) << 4) | (len as u64)
            }
            Self::DeadCardConsecutivePairs {
                start_rank,
                num_pairs,
            } => 0x0800 | ((start_rank as u64) << 4) | (num_pairs as u64),
            Self::HighestUnseenBoss => 0x0900,
            Self::FinishPlace { placement } => 0x0F00 | placement as u64,
            Self::RemainingPlayers => 0x1000,
            Self::PassOnCombo {
                trick_index,
                facing_combo,
            } => 0x0A00_0000 | ((trick_index as u64) << 16) | (facing_combo.high_card as u64),
            Self::CurrentTrickPassLock { trick_index } => 0x0B00_0000 | (trick_index as u64),
            Self::CardPresenceSet { cards } => {
                0x0C00_0000_0000
                    | ((cards[0] as u64) << 24)
                    | ((cards[1] as u64) << 16)
                    | ((cards[2] as u64) << 8)
                    | (cards[3] as u64)
            }
            Self::RelativeOrderPair { card_a, card_b } => {
                let (lo, hi) = if card_a < card_b {
                    (card_a, card_b)
                } else {
                    (card_b, card_a)
                };
                0x0D00_0000 | ((lo as u64) << 8) | (hi as u64)
            }
            Self::TrickSequence { trick_index, .. } => 0x0E00_0000 | (trick_index as u64),
        }
    }

    /// Strict timeout budget in milliseconds scaled by complexity and `MemoryLevel`.
    pub const fn default_timeout_ms(&self, level: MemoryLevel) -> u32 {
        let is_l5 = matches!(level, MemoryLevel::L5Grandmaster);
        match self {
            Self::Tactical { code, .. } => match code {
                1 => 6000, 2 | 3 => 9000, 4 | 5 => 11000, _ => 15000,
            },
            Self::CanBeat { .. } => 9000,
            Self::PairOdds { .. } => 15000,
            Self::UnseenRankCount { .. }
            | Self::OpponentCardCount { .. }
            | Self::DeadCardQuad { .. }
            | Self::DeadCardStraight { .. }
            | Self::DeadCardConsecutivePairs { .. }
            | Self::HighestUnseenBoss
            | Self::RelativeOrderPair { .. }
            | Self::BombHistory {
                ask_cutter_seat: false,
            } => {
                if is_l5 {
                    4_000
                } else {
                    5_000
                }
            }
            Self::MissingSuit { .. }
            | Self::FinishPlace { .. }
            | Self::RemainingPlayers
            | Self::OwnerAttribution { .. }
            | Self::BombHistory {
                ask_cutter_seat: true,
            }
            | Self::PassOnCombo { .. }
            | Self::CurrentTrickPassLock { .. }
            | Self::CardPresenceSet { .. } => {
                if is_l5 {
                    5_500
                } else {
                    7_000
                }
            }
            Self::TrickSequence { .. } => 12_000,
        }
    }
}

/// Typed structured response submitted by the UI or test harness (10 variants).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbeAnswer {
    SuitMask(u8),
    Count(u8),
    BombMaskAndSeat {
        bomb_kinds_mask: u8,
        cutter_seat: Option<PlayerId>,
    },
    Seat(PlayerId),
    SeatMask(u8),
    Bool(bool),
    CardId(u8),
    SubsetMask(u8),
    EarlierCardChoice(u8),
    OrderedTrickSteps(Vec<u8>),
}

impl ProbeAnswer {
    /// Returns `true` when the submitted answer represents an empty/unselected state on timeout.
    pub fn is_empty_selection(&self) -> bool {
        match self {
            Self::SuitMask(m) | Self::SeatMask(m) | Self::SubsetMask(m) => *m == 0,
            Self::OrderedTrickSteps(v) => v.is_empty(),
            _ => false,
        }
    }
}

/// Immutable generated probe prompt and deterministic ground truth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeInstance {
    pub probe_id: u32,
    pub kind: ProbeKind,
    pub fired_at_event_seq: u32,
    pub last_relevant_event_seq: u32,
    pub played_cards_at_fire: u8,
    pub window: TriggerWindow,
    pub payload: ProbePayload,
    pub expected: ProbeAnswer,
    pub timeout_ms: u32,
}

/// Decision returned by `ProbeScheduler::evaluate`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbeDecision {
    None,
    Trigger(ProbeInstance),
}

/// Base difficulty-tier weight per `(MemoryLevel, ProbeKind)`.
pub const fn base_level_probe_weight(level: MemoryLevel, kind: ProbeKind) -> f32 {
    match (level, kind) {
        (_, ProbeKind::FinishRecall) => 1.0,
        (MemoryLevel::L1PigsAndBombs, ProbeKind::MissingSuitRecall) => 1.6,
        (MemoryLevel::L1PigsAndBombs, ProbeKind::UnseenCountRecall) => 1.2,
        (MemoryLevel::L1PigsAndBombs, ProbeKind::BombAndCutHistory) => 1.0,
        (MemoryLevel::L1PigsAndBombs, _) => 0.0,

        (MemoryLevel::L2HighTier, ProbeKind::MissingSuitRecall) => 1.4,
        (MemoryLevel::L2HighTier, ProbeKind::UnseenCountRecall) => 1.0,
        (MemoryLevel::L2HighTier, ProbeKind::BombAndCutHistory) => 0.8,
        (MemoryLevel::L2HighTier, ProbeKind::OwnerAttribution) => 1.6,
        (MemoryLevel::L2HighTier, _) => 0.0,

        (MemoryLevel::L3MidHighInference, ProbeKind::MissingSuitRecall) => 1.2,
        (MemoryLevel::L3MidHighInference, ProbeKind::UnseenCountRecall) => 1.0,
        (MemoryLevel::L3MidHighInference, ProbeKind::BombAndCutHistory) => 0.7,
        (MemoryLevel::L3MidHighInference, ProbeKind::OwnerAttribution) => 1.3,
        (MemoryLevel::L3MidHighInference, ProbeKind::DeadCardInference) => 1.4,
        (MemoryLevel::L3MidHighInference, ProbeKind::PassSignalInference) => 1.4,
        (MemoryLevel::L3MidHighInference, _) => 0.0,

        (MemoryLevel::L4Full52Presence, ProbeKind::MissingSuitRecall) => 1.2,
        (MemoryLevel::L4Full52Presence, ProbeKind::UnseenCountRecall) => 0.9,
        (MemoryLevel::L4Full52Presence, ProbeKind::BombAndCutHistory) => 0.6,
        (MemoryLevel::L4Full52Presence, ProbeKind::OwnerAttribution) => 1.1,
        (MemoryLevel::L4Full52Presence, ProbeKind::DeadCardInference) => 1.2,
        (MemoryLevel::L4Full52Presence, ProbeKind::PassSignalInference) => 1.1,
        (MemoryLevel::L4Full52Presence, ProbeKind::CardPresenceSet) => 1.6,
        (MemoryLevel::L4Full52Presence, _) => 0.0,

        (MemoryLevel::L5Grandmaster, ProbeKind::MissingSuitRecall) => 0.9,
        (MemoryLevel::L5Grandmaster, ProbeKind::UnseenCountRecall) => 0.7,
        (MemoryLevel::L5Grandmaster, ProbeKind::BombAndCutHistory) => 0.6,
        (MemoryLevel::L5Grandmaster, ProbeKind::OwnerAttribution) => 1.3,
        (MemoryLevel::L5Grandmaster, ProbeKind::DeadCardInference) => 1.0,
        (MemoryLevel::L5Grandmaster, ProbeKind::PassSignalInference) => 1.1,
        (MemoryLevel::L5Grandmaster, ProbeKind::CardPresenceSet) => 1.1,
        (MemoryLevel::L5Grandmaster, ProbeKind::RelativeOrderPair) => 1.5,
        (MemoryLevel::L5Grandmaster, ProbeKind::TrickSequenceReconstruction) => 1.8,
    }
}

/// Computes the adaptive probe selection weight (`MEMORY_TRAINING_SPEC.md` §7.3).
pub fn compute_probe_weight(
    level: MemoryLevel,
    profile: Option<&UserMemoryProfile>,
    kind: ProbeKind,
) -> f32 {
    let base = base_level_probe_weight(level, kind);
    if base <= 0.0 {
        return 0.0;
    }
    let Some(prof) = profile else {
        return base;
    };
    let err = prof.error_ema[kind.primary_error_kind() as usize].clamp(0.0, 1.0);
    let mult = (1.0 + 3.0 * err).clamp(1.0, 4.0);
    base * mult
}

/// Persist only the past T05 classes. No live answer leaves the worker.
#[derive(Clone, Debug, Default)]
pub struct InformationGainFilter {
    recent: std::collections::VecDeque<bool>,
}

impl InformationGainFilter {
    pub fn record(&mut self, yes: bool) {
        if self.recent.len() == 20 {
            self.recent.pop_front();
        }
        self.recent.push_back(yes);
    }

    fn weight(&self, q: &ProbePayload, answer: &ProbeAnswer, base: f32) -> f32 {
        match (q, answer) {
            (ProbePayload::Tactical { code: 7, confidence: 0..=9, .. }, _) => 0.0,
            (ProbePayload::Tactical { code: 5, .. }, ProbeAnswer::Count(n)) => {
                let matches = self.recent.iter().filter(|&&v| v == (*n == 1)).count();
                if matches * 5 > self.recent.len() * 3 { base * 0.3 } else { base }
            }
            _ => base,
        }
    }
}

/// Zero-cheat deterministic stochastic scheduler for in-game recall probes.
#[derive(Clone, Debug)]
pub struct ProbeScheduler {
    pub config: MemoryConfig,
    pub probes_fired: u16,
    pub last_probe_event_seq: Option<u32>,
    next_probe_id: u32,
    finish_probes: u16,
    last_finish_stage: usize,
    asked_fingerprints: Vec<u64>,
    pub tactical_errors: [u32; 6],
    pub information_gain: InformationGainFilter,
}

impl ProbeScheduler {
    pub fn new(config: MemoryConfig) -> Self {
        Self {
            config,
            probes_fired: 0,
            last_probe_event_seq: None,
            next_probe_id: 1,
            finish_probes: 0,
            last_finish_stage: 0,
            asked_fingerprints: Vec::new(),
            tactical_errors: [0; 6],
            information_gain: InformationGainFilter::default(),
        }
    }

    /// Evaluates whether to interrupt the round with an in-game probe after ingesting `newly_ingested` events.
    ///
    /// Strictly reads ONLY `(ledger, public, profile)` — never hidden opponent hands.
    pub fn evaluate(
        &mut self,
        ledger: &MemoryLedger,
        public: &PublicObservation,
        newly_ingested: usize,
        profile: Option<&UserMemoryProfile>,
    ) -> ProbeDecision {
        if public.phase == PublicPhase::Terminal || public.event_history.is_empty() {
            return ProbeDecision::None;
        }
        if newly_ingested == 0 {
            return ProbeDecision::None;
        }
        let Some(last_ev) = public.event_history.last() else {
            return ProbeDecision::None;
        };
        if matches!(
            last_ev,
            PublicEvent::PlayerFinished { .. } | PublicEvent::ToiTrangWon { .. }
        ) {
            return ProbeDecision::None;
        }

        let event_seq = public.event_history.len() as u32;
        if event_seq < self.config.cadence.min_events_from_start() {
            return ProbeDecision::None;
        }

        let strategic = !self.config.exact_recall;
        if strategic {
            let cap = match self.config.cadence {
                crate::ProbeCadence::Light => 1,
                crate::ProbeCadence::Standard => 2,
                crate::ProbeCadence::Intensive => 4,
            };
            if self.probes_fired >= cap || public.phase != PublicPhase::Playing {
                return ProbeDecision::None;
            }
        }
        let min_cd = self.config.cadence.min_cooldown_events() + if strategic { 4 } else { 0 };
        let events_since_last = match self.last_probe_event_seq {
            Some(prev) => event_seq.saturating_sub(prev),
            None => event_seq,
        };
        if self.last_probe_event_seq.is_some() && events_since_last < min_cd {
            return ProbeDecision::None;
        }

        let decision_window = strategic && self.config.level.as_u8() == 5
            && public.current_turn == ledger.human_seat && ledger.my_hand.len() > 1;
        let Some(window) = classify_trigger_window(ledger, public, newly_ingested)
            .or_else(|| decision_window.then_some(TriggerWindow::HumanTurnAnchor)) else {
            return ProbeDecision::None;
        };

        // A longer placement game gets its own small allowance. Never interrupt
        // the finishing play, a hidden cut window, or the normal cooldown.
        let stage = public.finished_order.len();
        let limit = if self.config.cadence == crate::ProbeCadence::Light { 1 } else { 2 };
        if !strategic && public.config.game_mode == tienlen_core::GameMode::NhatNhiBaBet
            && public.phase == PublicPhase::Playing
            && (1..=2).contains(&stage)
            && stage > self.last_finish_stage
            && self.finish_probes < limit
        {
            if let Some(index) = public.event_history.iter().rposition(|ev| {
                matches!(ev, PublicEvent::PlayerFinished { placement, .. } if *placement as usize == stage)
            }) {
                let seq = index as u32 + 1;
                if event_seq >= seq + 2 {
                    let (payload, expected) = if stage == 2 && self.config.match_seed & 1 == 0 {
                        let remaining = public.finished_order.iter().fold(0b1111u8,
                            |mask, seat| mask & !(1 << seat.index()));
                        (ProbePayload::RemainingPlayers, ProbeAnswer::SeatMask(remaining))
                    } else {
                        (ProbePayload::FinishPlace { placement: stage as u8 },
                            ProbeAnswer::Seat(public.finished_order[stage - 1]))
                    };
                    self.last_finish_stage = stage;
                    self.finish_probes += 1;
                    return self.trigger(ProbeInstance {
                        probe_id: 0,
                        kind: payload.kind(),
                        fired_at_event_seq: event_seq,
                        last_relevant_event_seq: seq,
                        played_cards_at_fire: ledger.played_mask.len(),
                        window,
                        timeout_ms: payload.default_timeout_ms(self.config.level),
                        payload,
                        expected,
                    });
                }
            }
        }
        if self.probes_fired - self.finish_probes >= self.config.cadence.max_probes_per_round() {
            return ProbeDecision::None;
        }

        let p_fire = self.compute_fire_probability(
            ledger,
            public,
            window,
            newly_ingested,
            events_since_last,
            min_cd,
            profile,
        );

        let mut rng = SplitMix64::new(
            self.config.match_seed
                ^ PROBE_SALT
                ^ ((event_seq as u64) << 16)
                ^ (self.probes_fired as u64),
        );
        let u = ((rng.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
        if u >= p_fire as f64 * if decision_window { 2.4 } else if strategic { 0.8 } else { 1.0 } {
            return ProbeDecision::None;
        }

        let candidates = self.build_eligible_probes(ledger, public, window, profile);
        if candidates.is_empty() {
            return ProbeDecision::None;
        }

        let total_weight: f32 = candidates.iter().map(|(_, w)| *w).sum();
        if total_weight <= 0.0 {
            return ProbeDecision::None;
        }
        let target = (((rng.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))) as f32
            * total_weight;
        let mut acc = 0.0f32;
        let mut chosen_idx = candidates.len() - 1;
        for (idx, (_, w)) in candidates.iter().enumerate() {
            acc += *w;
            if target <= acc {
                chosen_idx = idx;
                break;
            }
        }

        self.trigger(candidates.into_iter().nth(chosen_idx).unwrap().0)
    }

    fn trigger(&mut self, mut probe: ProbeInstance) -> ProbeDecision {
        if let (ProbePayload::Tactical { code: 5, .. }, ProbeAnswer::Count(n)) = (&probe.payload, &probe.expected) {
            self.information_gain.record(*n == 1);
        }
        probe.probe_id = self.next_probe_id;
        self.next_probe_id += 1;
        self.probes_fired += 1;
        self.last_probe_event_seq = Some(probe.fired_at_event_seq);
        self.asked_fingerprints.push(probe.payload.fingerprint());

        ProbeDecision::Trigger(probe)
    }

    /// Forces selection of an eligible probe at a specific trigger window (useful for deterministic drills/tests).
    pub fn build_eligible_probes(
        &self,
        ledger: &MemoryLedger,
        public: &PublicObservation,
        window: TriggerWindow,
        profile: Option<&UserMemoryProfile>,
    ) -> Vec<(ProbeInstance, f32)> {
        let level = self.config.level;
        let spec = level.focus_spec();
        let event_seq = public.event_history.len() as u32;
        let played_count = ledger.played_mask.len();
        let mut out: Vec<(ProbeInstance, f32)> = Vec::new();

        if !self.config.exact_recall {
            crate::strategy::questions(ledger, public, level.as_u8(), |payload, expected, weight| {
                let multiplier = match &payload {
                    ProbePayload::Tactical {code,..} => adaptive_weight(*code, self.tactical_errors),
                    _ => 1.,
                };
                let weight = self.information_gain.weight(&payload, &expected, weight) * multiplier;
                self.push_if_fresh(&mut out, payload, expected, event_seq, event_seq,
                    played_count, window, weight);
            });
            return out;
        }

        // 1. MissingSuitRecall
        let w_suit = compute_probe_weight(level, profile, ProbeKind::MissingSuitRecall);
        if w_suit > 0.0 {
            for rank in 0..13u8 {
                let r_mask = tienlen_core::rank_mask(rank);
                if (spec.exact_suit_mask.0 & r_mask) == 0 {
                    continue;
                }
                if !ledger.rank_has_played_card(rank) {
                    continue;
                }
                let polarity = if (event_seq.wrapping_add(rank as u32) & 1) == 0 {
                    QueryPolarity::Unseen
                } else {
                    QueryPolarity::Played
                };
                let expected_mask = match polarity {
                    QueryPolarity::Unseen => ledger.unseen_suit_mask(rank),
                    QueryPolarity::Played => ledger.played_suit_mask(rank),
                };
                let payload = ProbePayload::MissingSuit { rank, polarity };
                let mut weight = w_suit;
                if let Some(prof) = profile {
                    if rank == 12 {
                        weight *= 1.0 + 2.0 * prof.error_ema[MemoryErrorKind::MissedPig as usize];
                    }
                    // Boost ranks with split red or black suits when suit confusion is elevated
                    let red_split = ((ledger.played_suit_mask(rank) & 0b1100).count_ones() == 1)
                        && ((ledger.unseen_suit_mask(rank) & 0b1100).count_ones() == 1);
                    let blk_split = ((ledger.played_suit_mask(rank) & 0b0011).count_ones() == 1)
                        && ((ledger.unseen_suit_mask(rank) & 0b0011).count_ones() == 1);
                    if red_split {
                        weight *= 1.0 + 1.8 * prof.suit_error_ema[0];
                    }
                    if blk_split {
                        weight *= 1.0 + 1.8 * prof.suit_error_ema[1];
                    }
                }
                self.push_if_fresh(
                    &mut out,
                    payload,
                    ProbeAnswer::SuitMask(expected_mask),
                    ledger.latest_played_seq_for_rank(rank),
                    event_seq,
                    played_count,
                    window,
                    weight,
                );
            }
        }

        // 2. UnseenCountRecall (Rank count + Opponent hand count)
        let w_cnt = compute_probe_weight(level, profile, ProbeKind::UnseenCountRecall);
        if w_cnt > 0.0 {
            for rank in 0..13u8 {
                let r_mask = tienlen_core::rank_mask(rank);
                if (spec.presence_mask.0 & r_mask) == 0 {
                    continue;
                }
                if !ledger.rank_has_played_card(rank) {
                    continue;
                }
                let payload = ProbePayload::UnseenRankCount { rank };
                let expected = ProbeAnswer::Count(ledger.unseen_rank_count(rank));
                let mut weight = w_cnt * 0.7;
                if rank == 12 {
                    weight *= 1.4;
                    if let Some(prof) = profile {
                        weight *= 1.0 + 2.0 * prof.error_ema[MemoryErrorKind::MissedPig as usize];
                    }
                }
                self.push_if_fresh(
                    &mut out,
                    payload,
                    expected,
                    ledger.latest_played_seq_for_rank(rank),
                    event_seq,
                    played_count,
                    window,
                    weight,
                );
            }

        }

        // 3. BombAndCutHistory
        let w_bomb = compute_probe_weight(level, profile, ProbeKind::BombAndCutHistory);
        if w_bomb > 0.0 {
            let ask_cutter_seat =
                !matches!(level, MemoryLevel::L1PigsAndBombs) && !ledger.bombs_seen.is_empty();
            let mut bomb_kinds_mask = 0u8;
            for b in &ledger.bombs_seen {
                match b.combo.kind {
                    tienlen_core::ComboKind::ConsecutivePairs(3) => bomb_kinds_mask |= 0b001,
                    tienlen_core::ComboKind::Quad => bomb_kinds_mask |= 0b010,
                    tienlen_core::ComboKind::ConsecutivePairs(k) if k >= 4 => {
                        bomb_kinds_mask |= 0b100
                    }
                    _ => {}
                }
            }
            let cutter_seat = if ask_cutter_seat {
                ledger.bombs_seen.last().map(|b| b.player)
            } else {
                None
            };
            let last_seq = ledger
                .bombs_seen
                .last()
                .map_or(event_seq, |b| b.event_seq);
            let payload = ProbePayload::BombHistory { ask_cutter_seat };
            let expected = ProbeAnswer::BombMaskAndSeat {
                bomb_kinds_mask,
                cutter_seat,
            };
            // Only ask bomb history at L1+ when either a bomb happened or mid/late round tension exists
            if !ledger.bombs_seen.is_empty() || played_count >= 16 {
                self.push_if_fresh(
                    &mut out,
                    payload,
                    expected,
                    last_seq,
                    event_seq,
                    played_count,
                    window,
                    w_bomb,
                );
            }
        }

        // 4. OwnerAttribution (never asks about human's own played cards)
        let w_owner = compute_probe_weight(level, profile, ProbeKind::OwnerAttribution);
        if w_owner > 0.0 && !spec.owner_attribution_mask.is_empty() {
            let elig_cards = ledger.opponent_played_cards_mask() & spec.owner_attribution_mask;
            for cid in elig_cards.iter() {
                if let Some(owner) = ledger.card_owner[cid as usize] {
                    let payload = ProbePayload::OwnerAttribution { card_id: cid };
                    let expected = ProbeAnswer::Seat(owner);
                    let mut weight = w_owner / (elig_cards.len().max(1) as f32).sqrt();
                    if let Some(prof) = profile {
                        let rel = owner.distance_from(ledger.human_seat) as usize;
                        weight *= 1.0 + 2.5 * prof.relative_seat_error_ema[rel];
                        if rank_of(cid) == 12 {
                            weight *=
                                1.0 + 2.0 * prof.error_ema[MemoryErrorKind::MissedPig as usize];
                        }
                    }
                    let last_seq = ledger.card_played_seq[cid as usize].unwrap_or(1);
                    self.push_if_fresh(
                        &mut out,
                        payload,
                        expected,
                        last_seq,
                        event_seq,
                        played_count,
                        window,
                        weight,
                    );
                }
            }
        }

        // 5. DeadCardInference (L3..=L5)
        let w_dead = compute_probe_weight(level, profile, ProbeKind::DeadCardInference);
        if w_dead > 0.0 && spec.enables_dead_card_inference {
            let min_rank = if matches!(level, MemoryLevel::L3MidHighInference) {
                6u8
            } else {
                0u8
            };
            for r in min_rank..13u8 {
                let played_r = ledger.played_suit_mask(r).count_ones();
                if played_r == 0 && ledger.unseen_rank_count(r) == 4 {
                    continue;
                }
                if played_r >= 1 || ledger.unseen_rank_count(r) < 4 {
                    let payload = ProbePayload::DeadCardQuad { rank: r };
                    let ans = ledger.can_opponents_hold_quad(r);
                    self.push_if_fresh(
                        &mut out,
                        payload,
                        ProbeAnswer::Bool(ans),
                        ledger.latest_played_seq_for_rank(r).max(1),
                        event_seq,
                        played_count,
                        window,
                        w_dead * 0.25,
                    );
                }
            }
            for s in min_rank..=8u8 {
                let len = 4u8;
                let span_mask = (0..len).fold(0u64, |acc, d| acc | tienlen_core::rank_mask(s + d));
                if (ledger.played_mask.0 & span_mask) != 0 {
                    let payload = ProbePayload::DeadCardStraight { start_rank: s, len };
                    let ans = ledger.can_opponents_hold_straight(s, len);
                    let last_seq = ledger.latest_played_seq_in_mask(CardMask(span_mask)).max(1);
                    self.push_if_fresh(
                        &mut out,
                        payload,
                        ProbeAnswer::Bool(ans),
                        last_seq,
                        event_seq,
                        played_count,
                        window,
                        w_dead * 0.30,
                    );
                }
            }
            for s in min_rank..=9u8 {
                let num_pairs = 3u8;
                let span_mask =
                    (0..num_pairs).fold(0u64, |acc, d| acc | tienlen_core::rank_mask(s + d));
                if (ledger.played_mask.0 & span_mask) != 0 {
                    let payload = ProbePayload::DeadCardConsecutivePairs {
                        start_rank: s,
                        num_pairs,
                    };
                    let ans = ledger.can_opponents_hold_consecutive_pairs(s, num_pairs);
                    let last_seq = ledger.latest_played_seq_in_mask(CardMask(span_mask)).max(1);
                    self.push_if_fresh(
                        &mut out,
                        payload,
                        ProbeAnswer::Bool(ans),
                        last_seq,
                        event_seq,
                        played_count,
                        window,
                        w_dead * 0.25,
                    );
                }
            }
            if let Some(boss) = ledger.highest_unseen_single() {
                if (spec.exact_suit_mask.0 & tienlen_core::card_bit(boss)) != 0
                    && (ledger.played_mask.0 & HIGH_TIER_MASK) != 0
                {
                    let last_seq = ledger
                        .latest_played_seq_in_mask(CardMask(HIGH_TIER_MASK))
                        .max(1);
                    self.push_if_fresh(
                        &mut out,
                        ProbePayload::HighestUnseenBoss,
                        ProbeAnswer::CardId(boss),
                        last_seq,
                        event_seq,
                        played_count,
                        window,
                        w_dead * 0.60,
                    );
                }
            }
        }

        // 6. PassSignalInference (L3..=L5)
        let w_pass = compute_probe_weight(level, profile, ProbeKind::PassSignalInference);
        if w_pass > 0.0 && spec.enables_pass_inference {
            // Past/recent passes against high or significant plays
            for pr in ledger.pass_records.iter().rev().take(6) {
                if pr.player == ledger.human_seat {
                    continue;
                }
                if rank_of(pr.facing_combo.high_card) < 6 {
                    continue;
                }
                let mut seat_mask = 0u8;
                let mut latest_seq = pr.event_seq;
                for other in &ledger.pass_records {
                    if other.trick_index == pr.trick_index
                        && other.facing_combo == pr.facing_combo
                        && other.player != ledger.human_seat
                    {
                        seat_mask |= other.player.bit();
                        if other.event_seq > latest_seq {
                            latest_seq = other.event_seq;
                        }
                    }
                }
                if seat_mask != 0 {
                    let payload = ProbePayload::PassOnCombo {
                        trick_index: pr.trick_index,
                        facing_combo: pr.facing_combo,
                    };
                    self.push_if_fresh(
                        &mut out,
                        payload,
                        ProbeAnswer::SeatMask(seat_mask),
                        latest_seq,
                        event_seq,
                        played_count,
                        window,
                        w_pass * 0.55,
                    );
                }
            }
            if let (Some(trick_idx), Some(cur_trick)) =
                (ledger.open_trick_index(), public.current_trick)
            {
                let opp_passed = cur_trick.passed_mask & !(ledger.human_seat.bit());
                if opp_passed != 0 {
                    let last_pass_seq = ledger
                        .pass_records
                        .iter()
                        .rev()
                        .find(|r| r.trick_index == trick_idx && r.player != ledger.human_seat)
                        .map_or(event_seq, |r| r.event_seq);
                    self.push_if_fresh(
                        &mut out,
                        ProbePayload::CurrentTrickPassLock {
                            trick_index: trick_idx,
                        },
                        ProbeAnswer::SeatMask(opp_passed),
                        last_pass_seq,
                        event_seq,
                        played_count,
                        window,
                        w_pass * 0.70,
                    );
                }
            }
        }

        // 7. CardPresenceSet (L4..=L5)
        let w_set = compute_probe_weight(level, profile, ProbeKind::CardPresenceSet);
        if w_set > 0.0 {
            let played_pool: Vec<u8> = if matches!(level, MemoryLevel::L4Full52Presence) {
                let low_played = ledger.played_mask & CardMask(LOW_TIER_MASK | (MID_HIGH_MASK & !JACK_TO_TWO_MASK));
                if low_played.len() >= 2 {
                    low_played.iter().collect()
                } else {
                    ledger.played_mask.iter().collect()
                }
            } else {
                ledger.played_mask.iter().collect()
            };
            let unseen_pool: Vec<u8> = if matches!(level, MemoryLevel::L4Full52Presence) {
                let low_unseen = ledger.unseen_mask & CardMask(LOW_TIER_MASK | (MID_HIGH_MASK & !JACK_TO_TWO_MASK));
                if low_unseen.len() >= 2 {
                    low_unseen.iter().collect()
                } else {
                    ledger.unseen_mask.iter().collect()
                }
            } else {
                ledger.unseen_mask.iter().collect()
            };

            if played_pool.len() >= 2 && unseen_pool.len() >= 2 {
                let mut set_rng = SplitMix64::new(
                    self.config.match_seed ^ 0x4341_5244_5345_5431 ^ (event_seq as u64),
                );
                let n_played = if (set_rng.next_u64() & 1) == 0 { 2 } else { 1 }.min(played_pool.len());
                let n_unseen = 4 - n_played;
                if unseen_pool.len() >= n_unseen {
                    let mut chosen: Vec<(u8, bool)> = Vec::with_capacity(4);
                    let mut used_mask = 0u64;
                    for _ in 0..n_played {
                        let start = (set_rng.next_u64() as usize) % played_pool.len();
                        for off in 0..played_pool.len() {
                            let c = played_pool[(start + off) % played_pool.len()];
                            if (used_mask & (1u64 << c)) == 0 {
                                used_mask |= 1u64 << c;
                                chosen.push((c, true));
                                break;
                            }
                        }
                    }
                    for _ in 0..n_unseen {
                        let start = (set_rng.next_u64() as usize) % unseen_pool.len();
                        for off in 0..unseen_pool.len() {
                            let c = unseen_pool[(start + off) % unseen_pool.len()];
                            if (used_mask & (1u64 << c)) == 0 {
                                used_mask |= 1u64 << c;
                                chosen.push((c, false));
                                break;
                            }
                        }
                    }
                    if chosen.len() == 4 {
                        // Sort ascending by card_id for deterministic canonical presentation
                        chosen.sort_by_key(|&(c, _)| c);
                        let cards = [chosen[0].0, chosen[1].0, chosen[2].0, chosen[3].0];
                        let mut expected_sub = 0u8;
                        let mut last_seq = 1u32;
                        for (i, &(c, is_played)) in chosen.iter().enumerate() {
                            if is_played {
                                expected_sub |= 1u8 << i;
                                if let Some(sq) = ledger.card_played_seq[c as usize] {
                                    if sq > last_seq {
                                        last_seq = sq;
                                    }
                                }
                            }
                        }
                        self.push_if_fresh(
                            &mut out,
                            ProbePayload::CardPresenceSet { cards },
                            ProbeAnswer::SubsetMask(expected_sub),
                            last_seq,
                            event_seq,
                            played_count,
                            window,
                            w_set,
                        );
                    }
                }
            }
        }

        // 8. RelativeOrderPair (L5)
        let w_ord = compute_probe_weight(level, profile, ProbeKind::RelativeOrderPair);
        if w_ord > 0.0 && spec.enables_sequence_reconstruction {
            let opp_played: Vec<(u8, u32)> = ledger
                .opponent_played_cards_mask()
                .iter()
                .filter_map(|cid| ledger.card_played_seq[cid as usize].map(|sq| (cid, sq)))
                .collect();
            if opp_played.len() >= 2 {
                let mut ord_rng = SplitMix64::new(
                    self.config.match_seed ^ 0x4F52_4445_5250_4149 ^ (event_seq as u64),
                );
                let mut attempts = 0usize;
                while attempts < 12 {
                    attempts += 1;
                    let ia = (ord_rng.next_u64() as usize) % opp_played.len();
                    let ib = (ord_rng.next_u64() as usize) % opp_played.len();
                    let (ca, sqa) = opp_played[ia];
                    let (cb, sqb) = opp_played[ib];
                    if ca != cb && sqa != sqb {
                        let earlier = if sqa < sqb { 0u8 } else { 1u8 };
                        let min_sq = sqa.min(sqb);
                        self.push_if_fresh(
                            &mut out,
                            ProbePayload::RelativeOrderPair {
                                card_a: ca,
                                card_b: cb,
                            },
                            ProbeAnswer::EarlierCardChoice(earlier),
                            min_sq,
                            event_seq,
                            played_count,
                            window,
                            w_ord,
                        );
                        break;
                    }
                }
            }
        }

        // 9. TrickSequenceReconstruction (L5)
        let w_seq = compute_probe_weight(level, profile, ProbeKind::TrickSequenceReconstruction);
        if w_seq > 0.0 && spec.enables_sequence_reconstruction {
            for tr in ledger.tricks.iter().rev().take(4) {
                if tr.winner.is_none() || !(2..=6).contains(&tr.steps.len()) {
                    continue;
                }
                let n = tr.steps.len();
                let mut perm: Vec<usize> = (0..n).collect();
                let mut shuf_rng = SplitMix64::new(
                    self.config.match_seed ^ 0x5452_4943_4B53_4551 ^ (tr.trick_index as u64),
                );
                for i in (1..n).rev() {
                    let j = (shuf_rng.next_u64() as usize) % (i + 1);
                    perm.swap(i, j);
                }
                // Guarantee candidate chips are never trivially pre-sorted when n >= 2
                if perm.iter().enumerate().all(|(i, &p)| i == p) {
                    perm.swap(0, 1);
                }
                let candidate_chips: Vec<TrickStep> =
                    perm.iter().map(|&orig| tr.steps[orig]).collect();
                let mut expected_order = vec![0u8; n];
                for (chip_idx, &orig_pos) in perm.iter().enumerate() {
                    expected_order[orig_pos] = chip_idx as u8;
                }
                let last_seq = tr.steps.last().map_or(event_seq, |s| s.event_seq());
                self.push_if_fresh(
                    &mut out,
                    ProbePayload::TrickSequence {
                        trick_index: tr.trick_index,
                        candidate_chips,
                    },
                    ProbeAnswer::OrderedTrickSteps(expected_order),
                    last_seq,
                    event_seq,
                    played_count,
                    window,
                    w_seq,
                );
            }
        }

        // Fallback L1 missing suit if rank 12 had 0 played yet (should rarely happen if played >= 4)
        // or return collected candidates.
        let _ = card_id(0, 0);
        let _ = FULL_DECK_MASK;
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn push_if_fresh(
        &self,
        out: &mut Vec<(ProbeInstance, f32)>,
        payload: ProbePayload,
        expected: ProbeAnswer,
        last_relevant_event_seq: u32,
        fired_at_event_seq: u32,
        played_cards_at_fire: u8,
        window: TriggerWindow,
        weight: f32,
    ) {
        if weight <= 0.0 {
            return;
        }
        let fp = payload.fingerprint();
        if self.asked_fingerprints.contains(&fp) {
            return;
        }
        let kind = payload.kind();
        let timeout_ms = payload.default_timeout_ms(self.config.level);
        out.push((
            ProbeInstance {
                probe_id: 0,
                kind,
                fired_at_event_seq,
                last_relevant_event_seq: last_relevant_event_seq.min(fired_at_event_seq).max(1),
                played_cards_at_fire,
                window,
                payload,
                expected,
                timeout_ms,
            },
            weight,
        ));
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_fire_probability(
        &self,
        ledger: &MemoryLedger,
        public: &PublicObservation,
        window: TriggerWindow,
        newly_ingested: usize,
        events_since_last: u32,
        min_cooldown: u32,
        profile: Option<&UserMemoryProfile>,
    ) -> f32 {
        let mut w_played = (ledger.played_mask.len() as f32 / 44.0).clamp(0.0, 1.0);
        if let Some(prof) = profile {
            if prof.phase_error_ema[2] > prof.phase_error_ema[0] + 0.15 {
                w_played = (w_played * 1.25).clamp(0.0, 1.0);
            }
        }

        let start = public.event_history.len().saturating_sub(newly_ingested.max(3));
        let recent = &public.event_history[start..];
        let mut has_two_or_bomb = 0.0f32;
        let mut high_cards = 0u32;
        let mut total_recent_cards = 0u32;

        for ev in recent {
            if let PublicEvent::ComboPlayed { combo, is_cut, .. } = ev {
                if *is_cut
                    || matches!(
                        combo.kind,
                        tienlen_core::ComboKind::Quad | tienlen_core::ComboKind::ConsecutivePairs(_)
                    )
                    || (combo.mask.0 & TWOS_MASK) != 0
                {
                    has_two_or_bomb = 1.0;
                }
                high_cards += (combo.mask.0 & JACK_TO_TWO_MASK).count_ones();
                total_recent_cards += combo.mask.len() as u32;
            }
        }

        let recent_high_density = if total_recent_cards > 0 {
            (high_cards as f32 / total_recent_cards as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let is_trick_boundary = if matches!(window, TriggerWindow::TrickBoundary) {
            1.0
        } else {
            0.0
        };
        let is_pass_wave = if matches!(window, TriggerWindow::PassWave) {
            1.0
        } else {
            0.0
        };

        let w_salience = 0.35 * has_two_or_bomb
            + 0.25 * is_trick_boundary
            + 0.20 * is_pass_wave
            + 0.20 * recent_high_density;

        let load_score = (0.45 * w_played + 0.55 * w_salience).clamp(0.05, 1.0);
        let delta_cd = events_since_last.saturating_sub(min_cooldown) as f32;
        let cooldown_ramp = (delta_cd / 8.0).clamp(0.25, 1.5);
        let base = self.config.cadence.base_rate();

        (base * (0.4 + 1.4 * load_score) * cooldown_ramp).clamp(0.02, 0.72)
    }
}

fn classify_trigger_window(
    ledger: &MemoryLedger,
    public: &PublicObservation,
    newly_ingested: usize,
) -> Option<TriggerWindow> {
    let start = public.event_history.len().saturating_sub(newly_ingested);
    let recent = &public.event_history[start..];

    // Priority: HighImpactPlay -> TrickBoundary -> PassWave -> HumanTurnAnchor
    for ev in recent.iter().rev() {
        if let PublicEvent::ComboPlayed { combo, is_cut, .. } = ev {
            if *is_cut
                || matches!(
                    combo.kind,
                    tienlen_core::ComboKind::Quad | tienlen_core::ComboKind::ConsecutivePairs(_)
                )
                || (combo.mask.0 & TWOS_MASK) != 0
            {
                return Some(TriggerWindow::HighImpactPlay);
            }
        }
    }

    for ev in recent.iter().rev() {
        if matches!(ev, PublicEvent::TrickWon { .. }) {
            return Some(TriggerWindow::TrickBoundary);
        }
    }

    if let Some(PublicEvent::Passed { .. }) = recent.last() {
        if let Some(trick) = public.current_trick {
            if trick.passed_mask.count_ones() >= 2 || trick.combo.high_card >= 36 {
                return Some(TriggerWindow::PassWave);
            }
        }
    }

    if public.current_turn == ledger.human_seat
        && public.current_trick.is_some()
        && ledger.tricks.len() >= 2
    {
        return Some(TriggerWindow::HumanTurnAnchor);
    }

    None
}

#[cfg(test)]
mod filter_tests {
    use super::*;
    #[test]
    fn only_reduce_overrepresented_class_in_last_twenty() {
        let mut filter = InformationGainFilter::default();
        let question = ProbePayload::Tactical {
            code: 5, prompt: String::new(), options: vec![], accepted: vec![], confidence: 0,
        };
        for i in 0..20 { filter.record(i >= 8); }
        let yes = ProbeAnswer::Count(1);
        let no = ProbeAnswer::Count(0);
        assert_eq!(filter.weight(&question,&yes,1.), 1.);
        filter.record(true);
        assert_eq!(filter.weight(&question,&yes,1.), 0.3);
        assert_eq!(filter.weight(&question,&no,1.), 1.);
        for _ in 0..20 { filter.record(false); }
        assert_eq!(filter.weight(&question,&no,1.), 0.3);
        assert_eq!(filter.weight(&question,&yes,1.), 1.);
    }
}

fn adaptive_weight(code: u8, errors: [u32; 6]) -> f32 {
    // Same six Phase 1 categories as utils/tactical.ts.
    let groups = [0usize, 1, 2, 1, 1, 3, 4, 5, 5];
    let Some(&group) = groups.get(code.wrapping_sub(1) as usize) else {return 1.};
    let mut order = [0,1,2,3,4,5];
    order.sort_by_key(|&i| std::cmp::Reverse(errors[i]));
    if errors[group] == 0 || !order[..2].contains(&group) {return 1.;}
    1. + errors[group] as f32 / errors[order[0]] as f32
}
#[test]
fn boosts_only_two_positive_error_groups() {
    let e = [0,4,1,2,0,8];
    assert_eq!(adaptive_weight(9,e),2.);
    assert_eq!(adaptive_weight(4,e),1.5);
    assert_eq!(adaptive_weight(6,e),1.);
    assert_eq!(adaptive_weight(5,[0;6]),1.);
}
