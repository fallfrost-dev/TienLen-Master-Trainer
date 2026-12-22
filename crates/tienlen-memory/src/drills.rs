use tienlen_core::{
    deal_hands, detect_toi_trang, pair_ranks12, present12, rank_counts_swar, rank_mask, rank_of,
    CardMask, PlayerId, RuleConfig, SplitMix64, TWOS_MASK,
};

use crate::forensics::{
    MatchForensicReport, MemoryErrorKind, ProbeAuditRecord, SuitConfusionDetail,
};
use crate::levels::{AssistanceMode, MemoryLevel, JACK_TO_TWO_MASK};
use crate::probes::{ProbeAnswer, ProbePayload};

pub const EMA_ALPHA: f32 = 0.25;
pub const MAX_DRILL_FILTER_ATTEMPTS: u16 = 4096;
const DRILL_ROTATE_SALT: u64 = 0x4452_494C_4C5F_524F;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LevelMasteryStats {
    pub combat_rounds: u32,
    pub probes_completed: u32,
    pub rolling_score_ema: f32,
    pub consecutive_sub_60: u8,
    pub late_phase_score_ema: f32,
}

/// Persistent rolling user cognitive profile updated across matches and drills.
#[derive(Clone, Debug, PartialEq)]
pub struct UserMemoryProfile {
    pub total_matches: u32,
    pub total_probes: u32,
    /// EMA error rate `[0.0..=1.0]` for each of the 6 `MemoryErrorKind`s.
    pub error_ema: [f32; 6],
    /// EMA error rate by rank tier: `[Low(3..=8), Mid(9..=10), High(J..=A), Pig(2)]`.
    pub rank_tier_error_ema: [f32; 4],
    /// EMA error rate by suit confusion type: `[Red(♦/♥), Black(♠/♣), CrossColor]`.
    pub suit_error_ema: [f32; 3],
    /// EMA error rate by relative opponent seat `(owner + 4 - human_seat) & 3` (indices `1..=3`).
    pub relative_seat_error_ema: [f32; 4],
    /// EMA error rate across round duration: `[Early, Mid, Late]`.
    pub phase_error_ema: [f32; 3],
    /// Rolling per-level mastery state (`L1..=L5`).
    pub level_mastery: [LevelMasteryStats; 5],
}

impl Default for UserMemoryProfile {
    fn default() -> Self {
        Self {
            total_matches: 0,
            total_probes: 0,
            error_ema: [0.0; 6],
            rank_tier_error_ema: [0.0; 4],
            suit_error_ema: [0.0; 3],
            relative_seat_error_ema: [0.0; 4],
            phase_error_ema: [0.0; 3],
            level_mastery: [LevelMasteryStats::default(); 5],
        }
    }
}

impl UserMemoryProfile {
    /// Updates rolling EMAs and mastery stats from a finalized `MatchForensicReport`.
    pub fn update_from_report(&mut self, report: &MatchForensicReport, human_seat: PlayerId) {
        self.total_matches += 1;
        self.total_probes += report.probe_audits.len() as u32;

        for audit in &report.probe_audits {
            self.update_from_audit(audit, human_seat);
        }

        if report.probe_audits.is_empty() {
            return;
        }
        let lvl_idx = report.level.index();
        if matches!(
            report.assistance_mode,
            AssistanceMode::CombatStandard | AssistanceMode::CombatProBlind
        ) {
            let stats = &mut self.level_mastery[lvl_idx];
            if stats.combat_rounds == 0 {
                stats.rolling_score_ema = report.latency_weighted_score;
            } else {
                stats.rolling_score_ema = ema_step(
                    stats.rolling_score_ema,
                    report.latency_weighted_score,
                    EMA_ALPHA,
                );
            }
            stats.combat_rounds += 1;
            stats.probes_completed += report.probe_audits.len() as u32;

            if report.latency_weighted_score < 60.0 {
                stats.consecutive_sub_60 = stats.consecutive_sub_60.saturating_add(1);
            } else {
                stats.consecutive_sub_60 = 0;
            }

            if let Some(late) = report.phase_scores[2] {
                if stats.late_phase_score_ema == 0.0 && stats.combat_rounds == 1 {
                    stats.late_phase_score_ema = late.weighted_score;
                } else {
                    stats.late_phase_score_ema =
                        ema_step(stats.late_phase_score_ema, late.weighted_score, EMA_ALPHA);
                }
            }
        }
    }

    fn update_from_audit(&mut self, audit: &ProbeAuditRecord, human_seat: PlayerId) {
        for err_kind in MemoryErrorKind::ALL {
            if !payload_can_test_error(&audit.probe.payload, err_kind) {
                continue;
            }
            let target = if audit.primary_error == Some(err_kind) {
                1.0
            } else if audit.secondary_errors.contains(&err_kind) {
                0.5
            } else {
                0.0
            };
            let idx = err_kind as usize;
            self.error_ema[idx] = ema_step(self.error_ema[idx], target, EMA_ALPHA);
        }

        if let Some(tier_idx) = payload_rank_tier(&audit.probe.payload) {
            let err_val = (1.0 - audit.accuracy_ratio).clamp(0.0, 1.0);
            self.rank_tier_error_ema[tier_idx] =
                ema_step(self.rank_tier_error_ema[tier_idx], err_val, EMA_ALPHA);
        }

        match audit.suit_detail {
            Some(SuitConfusionDetail::SameColorRed) => {
                self.suit_error_ema[0] = ema_step(self.suit_error_ema[0], 1.0, EMA_ALPHA);
            }
            Some(SuitConfusionDetail::SameColorBlack) => {
                self.suit_error_ema[1] = ema_step(self.suit_error_ema[1], 1.0, EMA_ALPHA);
            }
            Some(SuitConfusionDetail::CrossColor) => {
                self.suit_error_ema[2] = ema_step(self.suit_error_ema[2], 1.0, EMA_ALPHA);
            }
            None => {
                if matches!(audit.probe.payload, ProbePayload::MissingSuit { .. })
                    && audit.primary_error.is_none()
                {
                    self.suit_error_ema[0] = ema_step(self.suit_error_ema[0], 0.0, EMA_ALPHA);
                    self.suit_error_ema[1] = ema_step(self.suit_error_ema[1], 0.0, EMA_ALPHA);
                    self.suit_error_ema[2] = ema_step(self.suit_error_ema[2], 0.0, EMA_ALPHA);
                }
            }
        }

        if let ProbeAnswer::Seat(true_owner) = audit.probe.expected {
            let rel = true_owner.distance_from(human_seat) as usize;
            if rel > 0 {
                let target = if audit.accuracy_ratio < 1.0 { 1.0 } else { 0.0 };
                self.relative_seat_error_ema[rel] =
                    ema_step(self.relative_seat_error_ema[rel], target, EMA_ALPHA);
            }
        }

        let phase_idx = audit.phase_bucket as usize;
        let phase_err = (1.0 - audit.accuracy_ratio).clamp(0.0, 1.0);
        self.phase_error_ema[phase_idx] =
            ema_step(self.phase_error_ema[phase_idx], phase_err, EMA_ALPHA);
    }
}

#[inline]
fn ema_step(old: f32, target: f32, alpha: f32) -> f32 {
    ((1.0 - alpha) * old + alpha * target).clamp(0.0, 1.0)
}

fn payload_can_test_error(payload: &ProbePayload, err: MemoryErrorKind) -> bool {
    match err {
        MemoryErrorKind::MissedPig => match payload {
            ProbePayload::MissingSuit { rank, .. }
            | ProbePayload::UnseenRankCount { rank }
            | ProbePayload::DeadCardQuad { rank } => *rank == 12,
            ProbePayload::OwnerAttribution { card_id } => rank_of(*card_id) == 12,
            ProbePayload::CardPresenceSet { cards } => cards.iter().any(|&c| rank_of(c) == 12),
            ProbePayload::RelativeOrderPair { card_a, card_b } => {
                rank_of(*card_a) == 12 || rank_of(*card_b) == 12
            }
            ProbePayload::HighestUnseenBoss => true,
            _ => false,
        },
        MemoryErrorKind::SuitConfusion => matches!(
            payload,
            ProbePayload::MissingSuit { .. } | ProbePayload::CardPresenceSet { .. }
        ),
        MemoryErrorKind::OwnerAttributionError => matches!(
            payload,
            ProbePayload::OwnerAttribution { .. }
                | ProbePayload::BombHistory {
                    ask_cutter_seat: true
                }
                | ProbePayload::TrickSequence { .. }
        ),
        MemoryErrorKind::OrderSequenceError => matches!(
            payload,
            ProbePayload::RelativeOrderPair { .. } | ProbePayload::TrickSequence { .. }
                | ProbePayload::FinishPlace { .. } | ProbePayload::RemainingPlayers
        ),
        MemoryErrorKind::PhantomCardRecall => matches!(
            payload,
            ProbePayload::MissingSuit { .. }
                | ProbePayload::UnseenRankCount { .. }
                | ProbePayload::OpponentCardCount { .. }
                | ProbePayload::BombHistory { .. }
                | ProbePayload::DeadCardQuad { .. }
                | ProbePayload::DeadCardStraight { .. }
                | ProbePayload::DeadCardConsecutivePairs { .. }
                | ProbePayload::HighestUnseenBoss
                | ProbePayload::CardPresenceSet { .. }
                | ProbePayload::TrickSequence { .. }
        ),
        MemoryErrorKind::PassInferenceBlindness => matches!(
            payload,
            ProbePayload::PassOnCombo { .. } | ProbePayload::CurrentTrickPassLock { .. }
        ),
    }
}

fn payload_rank_tier(payload: &ProbePayload) -> Option<usize> {
    let rank = match payload {
        ProbePayload::MissingSuit { rank, .. }
        | ProbePayload::UnseenRankCount { rank }
        | ProbePayload::DeadCardQuad { rank } => *rank,
        ProbePayload::OwnerAttribution { card_id } => rank_of(*card_id),
        _ => return None,
    };
    Some(if rank <= 5 {
        0
    } else if rank <= 7 {
        1
    } else if rank <= 11 {
        2
    } else {
        3
    })
}

/// Targeted practice archetypes mapped from weakness profiles (`MEMORY_TRAINING_SPEC.md` §7.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DrillArchetype {
    PigWarfare,
    SuitMirrorClash,
    OwnerCrossfire,
    MidRankStraightStorm,
    PassTrapDiscipline,
    EnduranceSequence,
}

impl DrillArchetype {
    pub const ALL: [DrillArchetype; 6] = [
        Self::PigWarfare,
        Self::SuitMirrorClash,
        Self::OwnerCrossfire,
        Self::MidRankStraightStorm,
        Self::PassTrapDiscipline,
        Self::EnduranceSequence,
    ];

    pub const fn for_error(err: MemoryErrorKind) -> Self {
        match err {
            MemoryErrorKind::MissedPig => Self::PigWarfare,
            MemoryErrorKind::SuitConfusion => Self::SuitMirrorClash,
            MemoryErrorKind::OwnerAttributionError => Self::OwnerCrossfire,
            MemoryErrorKind::PhantomCardRecall => Self::MidRankStraightStorm,
            MemoryErrorKind::PassInferenceBlindness => Self::PassTrapDiscipline,
            MemoryErrorKind::OrderSequenceError => Self::EnduranceSequence,
        }
    }
}

/// Deterministic deal curated for a targeted drill (zero `ToiTrang`, full-strength Master AI).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrillDealResult {
    pub deal_seed: u64,
    pub hands: [CardMask; 4],
    pub archetype: DrillArchetype,
    pub fitness_score: u8,
    pub attempts_used: u16,
}

/// Bounded deterministic deal curation (`<= 4096` attempts, zero `ToiTrang`).
pub fn find_drill_deal(
    base_seed: u64,
    archetype: DrillArchetype,
    human_seat: PlayerId,
    profile: &UserMemoryProfile,
    config: &RuleConfig,
    is_first_game: bool,
) -> DrillDealResult {
    let toi_trang_cfg = RuleConfig {
        enable_toi_trang: true,
        ..*config
    };
    let mut best_result: Option<DrillDealResult> = None;

    for attempt in 0..MAX_DRILL_FILTER_ATTEMPTS {
        let mut sm = SplitMix64::new(
            base_seed ^ (attempt as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
        );
        let candidate_seed = sm.next_u64();
        let hands = deal_hands(candidate_seed);

        if has_any_toi_trang(&hands, &toi_trang_cfg, is_first_game) {
            continue;
        }

        let fitness = archetype_fitness(&hands, archetype, human_seat, profile);
        let candidate = DrillDealResult {
            deal_seed: candidate_seed,
            hands,
            archetype,
            fitness_score: fitness,
            attempts_used: attempt + 1,
        };

        if fitness >= 80 {
            return candidate;
        }

        let replace = match best_result {
            None => true,
            Some(prev) => fitness > prev.fitness_score,
        };
        if replace {
            best_result = Some(candidate);
        }
    }

    best_result.unwrap_or_else(|| {
        let hands = deal_hands(base_seed);
        DrillDealResult {
            deal_seed: base_seed,
            hands,
            archetype,
            fitness_score: archetype_fitness(&hands, archetype, human_seat, profile),
            attempts_used: MAX_DRILL_FILTER_ATTEMPTS,
        }
    })
}

fn has_any_toi_trang(hands: &[CardMask; 4], config: &RuleConfig, is_first_game: bool) -> bool {
    hands
        .iter()
        .any(|&h| detect_toi_trang(h, config, is_first_game).is_some())
}

fn archetype_fitness(
    hands: &[CardMask; 4],
    archetype: DrillArchetype,
    human_seat: PlayerId,
    profile: &UserMemoryProfile,
) -> u8 {
    match archetype {
        DrillArchetype::PigWarfare => {
            let human_twos = (hands[human_seat.index()].0 & TWOS_MASK).count_ones();
            let seats_with_twos = hands
                .iter()
                .filter(|h| (h.0 & TWOS_MASK) != 0)
                .count() as u32;
            let opp_bombs: u32 = PlayerId::ALL
                .into_iter()
                .filter(|&p| p != human_seat)
                .map(|p| count_bombs_in_hand(hands[p.index()]))
                .sum();

            let mut score = 0u32;
            if human_twos <= 1 {
                score += 35;
            }
            if seats_with_twos >= 3 {
                score += 35;
            } else if seats_with_twos == 2 {
                score += 15;
            }
            if opp_bombs >= 1 {
                score += 30;
            }
            score.min(100) as u8
        }

        DrillArchetype::SuitMirrorClash => {
            let red_bias = profile.suit_error_ema[0] >= profile.suit_error_ema[1];
            let mut target_splits = 0u32;
            let mut total_splits = 0u32;
            for r in 6..13u8 {
                let mut red_owners = [false; 4];
                let mut blk_owners = [false; 4];
                for p in PlayerId::ALL {
                    if p == human_seat {
                        continue;
                    }
                    let nib = ((hands[p.index()].0 >> (r * 4)) & 0xF) as u8;
                    if (nib & 0b1100) != 0 && (nib & 0b1100) != 0b1100 {
                        red_owners[p.index()] = true;
                    }
                    if (nib & 0b0011) != 0 && (nib & 0b0011) != 0b0011 {
                        blk_owners[p.index()] = true;
                    }
                }
                let red_split = red_owners.iter().filter(|&&b| b).count() >= 2;
                let blk_split = blk_owners.iter().filter(|&&b| b).count() >= 2;
                if red_split {
                    total_splits += 1;
                    if red_bias {
                        target_splits += 1;
                    }
                }
                if blk_split {
                    total_splits += 1;
                    if !red_bias {
                        target_splits += 1;
                    }
                }
            }
            let score = (target_splits * 20).min(60) + (total_splits * 10).min(40);
            score.min(100) as u8
        }

        DrillArchetype::OwnerCrossfire => {
            let mut worst_rel = 1usize;
            for r in 2..=3usize {
                if profile.relative_seat_error_ema[r] > profile.relative_seat_error_ema[worst_rel] {
                    worst_rel = r;
                }
            }
            let target_seat = PlayerId::new(human_seat.0 + worst_rel as u8);
            let mut score = 0u32;
            for p in PlayerId::ALL {
                if p == human_seat {
                    continue;
                }
                let cnt = (hands[p.index()].0 & JACK_TO_TWO_MASK).count_ones();
                if cnt >= 4 {
                    score += 25;
                } else if cnt >= 3 {
                    score += 15;
                }
            }
            let target_cnt = (hands[target_seat.index()].0 & JACK_TO_TWO_MASK).count_ones();
            if target_cnt >= 5 {
                score += 25;
            }
            score.min(100) as u8
        }

        DrillArchetype::MidRankStraightStorm => {
            let mut straight_seats = 0u32;
            let mut any_quad = false;
            for p in PlayerId::ALL {
                let h = hands[p.index()];
                if has_quad(h) {
                    any_quad = true;
                }
                if p == human_seat {
                    continue;
                }
                // Check straight connectivity in 6..=A (ranks 3..=11)
                let p12 = present12(h.0) & 0x0FF8;
                if (p12 & (p12 >> 1) & (p12 >> 2)) != 0 {
                    straight_seats += 1;
                }
            }
            let mut split_mid = 0u32;
            for r in 4..=10u8 {
                let opp_owners = PlayerId::ALL
                    .into_iter()
                    .filter(|&p| p != human_seat && (hands[p.index()].0 & rank_mask(r)) != 0)
                    .count();
                if opp_owners >= 2 {
                    split_mid += 1;
                }
            }
            let mut score = straight_seats * 25 + (split_mid * 5).min(25);
            if any_quad {
                score = score.saturating_sub(30);
            }
            score.min(100) as u8
        }

        DrillArchetype::PassTrapDiscipline => {
            let mut has_controller = false;
            let mut has_trapped_mid = false;
            for p in PlayerId::ALL {
                if p == human_seat {
                    continue;
                }
                let h = hands[p.index()];
                let aces_twos = (h.0 & (rank_mask(11) | rank_mask(12))).count_ones();
                let mids = (h.0 & (rank_mask(7) | rank_mask(8) | rank_mask(9))).count_ones();
                let twos = (h.0 & TWOS_MASK).count_ones();
                if aces_twos >= 2 {
                    has_controller = true;
                }
                if twos == 0 && mids >= 3 {
                    has_trapped_mid = true;
                }
            }
            let mut score = 0u32;
            if has_controller {
                score += 45;
            }
            if has_trapped_mid {
                score += 45;
            }
            if (hands[human_seat.index()].0 & TWOS_MASK).count_ones() <= 1 {
                score += 10;
            }
            score.min(100) as u8
        }

        DrillArchetype::EnduranceSequence => {
            let total_bombs: u32 = hands.iter().map(|&h| count_bombs_in_hand(h)).sum();
            let max_twos: u32 = hands
                .iter()
                .map(|&h| (h.0 & TWOS_MASK).count_ones())
                .max()
                .unwrap_or(0);
            let mut score = 100u32;
            score = score.saturating_sub(total_bombs * 35);
            if max_twos > 2 {
                score = score.saturating_sub(30);
            }
            score.min(100) as u8
        }
    }
}

fn count_bombs_in_hand(hand: CardMask) -> u32 {
    let c = rank_counts_swar(hand.0);
    let mut quads = 0u32;
    for r in 0..13 {
        if ((c >> (r * 4)) & 0xF) == 4 {
            quads += 1;
        }
    }
    let p2 = pair_ranks12(hand.0);
    let three_pairs = ((p2 & (p2 >> 1) & (p2 >> 2)) != 0) as u32;
    quads + three_pairs
}

fn has_quad(hand: CardMask) -> bool {
    let c = rank_counts_swar(hand.0);
    (0..13).any(|r| ((c >> (r * 4)) & 0xF) == 4)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressionRecommendation {
    PromoteTo(MemoryLevel),
    Hold,
    RemedialDrill(DrillArchetype),
}

/// Adaptive drill recommendation & level progression engine.
pub struct AdaptiveDrillScheduler;

impl AdaptiveDrillScheduler {
    /// Deterministic `arg_max` over `error_ema` (with Late-phase retention fallback).
    pub fn worst_weakness_archetype(profile: &UserMemoryProfile) -> DrillArchetype {
        let mut worst_err = MemoryErrorKind::MissedPig;
        let mut worst_val = -1.0f32;
        for kind in MemoryErrorKind::ALL {
            let v = profile.error_ema[kind as usize];
            if v > worst_val {
                worst_val = v;
                worst_err = kind;
            }
        }
        if worst_val <= 0.001 && profile.phase_error_ema[2] > profile.phase_error_ema[0] + 0.15 {
            return DrillArchetype::EnduranceSequence;
        }
        DrillArchetype::for_error(worst_err)
    }

    /// Selects the highest-priority `DrillArchetype` targeting the user's worst error EMA,
    /// with a 15% deterministic rotation floor so drills stay varied.
    pub fn recommend_archetype(profile: &UserMemoryProfile, rng_seed: u64) -> DrillArchetype {
        let mut rng = SplitMix64::new(rng_seed ^ DRILL_ROTATE_SALT ^ (profile.total_matches as u64));
        let u = ((rng.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
        if u < 0.15 {
            let idx = (rng.next_u64() as usize) % DrillArchetype::ALL.len();
            return DrillArchetype::ALL[idx];
        }
        Self::worst_weakness_archetype(profile)
    }

    /// Evaluates progression or remedial recommendation under `MEMORY_TRAINING_SPEC.md` §7.4.
    pub fn check_level_progression(
        profile: &UserMemoryProfile,
        current_level: MemoryLevel,
        _rng_seed: u64,
    ) -> ProgressionRecommendation {
        let stats = profile.level_mastery[current_level.index()];
        let severe_weakness = profile.error_ema.iter().any(|&e| e >= 0.40);
        if stats.consecutive_sub_60 >= 3 || severe_weakness {
            return ProgressionRecommendation::RemedialDrill(Self::worst_weakness_archetype(profile));
        }

        let eligible = match current_level {
            MemoryLevel::L1PigsAndBombs => {
                stats.combat_rounds >= 5
                    && stats.probes_completed >= 12
                    && stats.rolling_score_ema >= 82.0
                    && profile.error_ema[MemoryErrorKind::MissedPig as usize] <= 0.12
            }
            MemoryLevel::L2HighTier => {
                stats.combat_rounds >= 6
                    && stats.probes_completed >= 16
                    && stats.rolling_score_ema >= 82.0
                    && profile.error_ema[MemoryErrorKind::OwnerAttributionError as usize] <= 0.18
            }
            MemoryLevel::L3MidHighInference => {
                stats.combat_rounds >= 8
                    && stats.probes_completed >= 22
                    && stats.rolling_score_ema >= 80.0
                    && profile.error_ema[MemoryErrorKind::PassInferenceBlindness as usize] <= 0.20
                    && stats.late_phase_score_ema >= 70.0
            }
            MemoryLevel::L4Full52Presence => {
                stats.combat_rounds >= 10
                    && stats.probes_completed >= 28
                    && stats.rolling_score_ema >= 82.0
                    && profile.error_ema[MemoryErrorKind::PhantomCardRecall as usize] <= 0.15
            }
            MemoryLevel::L5Grandmaster => false,
        };

        if eligible {
            if let Some(next_lvl) = current_level.next() {
                return ProgressionRecommendation::PromoteTo(next_lvl);
            }
        }
        ProgressionRecommendation::Hold
    }
}
