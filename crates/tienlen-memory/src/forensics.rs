use tienlen_core::{card_name, rank_of, suit_of, CardMask, PlayerId, PublicObservation, PublicPhase};

use crate::ledger::MemoryLedger;
use crate::levels::{AssistanceMode, MemoryLevel};
use crate::probes::{ProbeAnswer, ProbeInstance, ProbePayload, QueryPolarity};

/// Exact 6-class memory error taxonomy (`MEMORY_TRAINING_SPEC.md` §6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MemoryErrorKind {
    /// Quên Heo: any recall failure involving rank 12 (`2♠, 2♣, 2♦, 2♥`).
    MissedPig = 0,
    /// Nhầm chất: right rank awareness, swapped `♦/♥` or `♠/♣`, or wrong suit within rank.
    SuitConfusion = 1,
    /// Nhớ đúng lá nhưng nhầm người đánh: correct card played status, wrong `PlayerId`.
    OwnerAttributionError = 2,
    /// Nhớ nhầm thứ tự trước/sau: inverted chronological order of plays/passes/tricks.
    OrderSequenceError = 3,
    /// Tưởng lá đã ra vẫn còn hoặc ngược lại: presence hallucination or timeout empty.
    PhantomCardRecall = 4,
    /// Bỏ qua tín hiệu Pass: missed pass on a key combo or pass-lock status.
    PassInferenceBlindness = 5,
}

impl MemoryErrorKind {
    pub const ALL: [MemoryErrorKind; 6] = [
        Self::MissedPig,
        Self::SuitConfusion,
        Self::OwnerAttributionError,
        Self::OrderSequenceError,
        Self::PhantomCardRecall,
        Self::PassInferenceBlindness,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SuitConfusionDetail {
    SameColorRed,
    SameColorBlack,
    CrossColor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhantomDetail {
    FalseUnseen,
    FalsePlayed,
    TimedOutEmpty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PhaseBucket {
    Early = 0,
    Mid = 1,
    Late = 2,
}

impl PhaseBucket {
    #[inline]
    pub const fn from_played_count(played_count: u8) -> Self {
        if played_count <= 14 {
            Self::Early
        } else if played_count <= 29 {
            Self::Mid
        } else {
            Self::Late
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum LagBucket {
    Short = 0,
    Medium = 1,
    Long = 2,
}

impl LagBucket {
    #[inline]
    pub const fn from_lag_events(lag_events: u32) -> Self {
        if lag_events <= 5 {
            Self::Short
        } else if lag_events <= 14 {
            Self::Medium
        } else {
            Self::Long
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ForensicGrade {
    Unrated,
    SPlus,
    S,
    A,
    B,
    C,
    D,
}

impl ForensicGrade {
    #[inline]
    pub fn from_score(score_0_to_100: f32) -> Self {
        if score_0_to_100 >= 98.0 {
            Self::SPlus
        } else if score_0_to_100 >= 92.0 {
            Self::S
        } else if score_0_to_100 >= 85.0 {
            Self::A
        } else if score_0_to_100 >= 70.0 {
            Self::B
        } else if score_0_to_100 >= 55.0 {
            Self::C
        } else {
            Self::D
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhaseStats {
    pub probe_count: u16,
    pub raw_accuracy_pct: f32,
    pub weighted_score: f32,
    pub median_latency_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorClassification {
    pub primary_error: Option<MemoryErrorKind>,
    pub secondary_errors: Vec<MemoryErrorKind>,
    pub suit_detail: Option<SuitConfusionDetail>,
    pub phantom_detail: Option<PhantomDetail>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProbeAuditRecord {
    pub probe: ProbeInstance,
    pub user_answer: Option<ProbeAnswer>,
    pub timed_out: bool,
    pub response_latency_ms: u64,
    pub accuracy_ratio: f32,
    pub weighted_score: f32,
    pub phase_bucket: PhaseBucket,
    pub lag_bucket: LagBucket,
    pub primary_error: Option<MemoryErrorKind>,
    pub secondary_errors: Vec<MemoryErrorKind>,
    pub suit_detail: Option<SuitConfusionDetail>,
    pub phantom_detail: Option<PhantomDetail>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TacticalBlindnessNote {
    pub event_seq: u32,
    pub trick_index: u16,
    pub related_error: MemoryErrorKind,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchForensicReport {
    pub timed: bool,
    pub match_seed: u64,
    pub level: MemoryLevel,
    pub assistance_mode: AssistanceMode,
    pub raw_accuracy_pct: f32,
    pub latency_weighted_score: f32,
    pub median_latency_ms: u64,
    pub grade: ForensicGrade,
    pub error_counts: [u16; 6],
    pub suit_confusion_breakdown: [u16; 3],
    pub seat_confusion_matrix: [[u16; 4]; 4],
    pub phase_scores: [Option<PhaseStats>; 3],
    pub retention_decay_index: Option<f32>,
    pub lag_accuracy: [Option<f32>; 3],
    pub probe_audits: Vec<ProbeAuditRecord>,
    /// Populated ONLY after `PublicPhase::Terminal`.
    pub full_deal_hands: Option<[CardMask; 4]>,
    pub tactical_blindness_notes: Vec<TacticalBlindnessNote>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForensicError {
    GameNotTerminal,
}

/// Computes `(accuracy_ratio, weighted_score)` in `[0.0, 1.0]`.
pub fn score_probe(
    probe: &ProbeInstance,
    user_answer: Option<&ProbeAnswer>,
    response_latency_ms: u64,
    timed_out: bool,
) -> (f32, f32) {
    let Some(ans) = user_answer else {
        return (0.0, 0.0);
    };
    if timed_out && unanswered(&probe.payload, ans) {
        return (0.0, 0.0);
    }

    if let (ProbePayload::Tactical { code: 9, accepted, .. }, ProbeAnswer::Count(choice)) =
        (&probe.payload, ans)
    {
        if *ans != probe.expected && accepted.contains(choice) {
            return (0.8, 0.8);
        }
    }
    let acc = match (&probe.expected, ans) {
        (ProbeAnswer::SuitMask(e), ProbeAnswer::SuitMask(a))
        | (ProbeAnswer::SeatMask(e), ProbeAnswer::SeatMask(a))
        | (ProbeAnswer::SubsetMask(e), ProbeAnswer::SubsetMask(a)) => bitmask_jaccard(*e, *a),

        (
            ProbeAnswer::BombMaskAndSeat {
                bomb_kinds_mask: em,
                cutter_seat: es,
            },
            ProbeAnswer::BombMaskAndSeat {
                bomb_kinds_mask: am,
                cutter_seat: as_seat,
            },
        ) => {
            let m_acc = bitmask_jaccard(*em, *am);
            if es.is_some() {
                let s_acc = if es == as_seat { 1.0 } else { 0.0 };
                0.5 * m_acc + 0.5 * s_acc
            } else {
                m_acc
            }
        }

        (ProbeAnswer::OrderedTrickSteps(e), ProbeAnswer::OrderedTrickSteps(a)) => {
            sequence_accuracy(e, a)
        }

        (ProbeAnswer::Count(e), ProbeAnswer::Count(a))
        | (ProbeAnswer::CardId(e), ProbeAnswer::CardId(a))
        | (ProbeAnswer::EarlierCardChoice(e), ProbeAnswer::EarlierCardChoice(a))
            if e == a =>
        {
            1.0
        }
        (ProbeAnswer::Seat(e), ProbeAnswer::Seat(a)) if e == a => 1.0,
        (ProbeAnswer::Bool(e), ProbeAnswer::Bool(a)) if e == a => 1.0,
        _ => 0.0,
    };

    if acc <= 0.0 {
        return (0.0, 0.0);
    }

    let t_fast = (probe.timeout_ms as f32) * 0.30;
    let t_max = (probe.timeout_ms as f32).max(t_fast + 1.0);
    let t = response_latency_ms as f32;
    let speed_factor = if t <= t_fast {
        1.0
    } else {
        let ratio = ((t - t_fast) / (t_max - t_fast)).clamp(0.0, 1.0);
        1.0 - 0.15 * ratio
    };

    (acc, acc * speed_factor)
}

#[inline]
fn unanswered(payload: &ProbePayload, answer: &ProbeAnswer) -> bool {
    // The client sends None for an untouched question, including on timeout.
    // An explicit "no suits left" is a valid response even at the deadline.
    answer.is_empty_selection() && !matches!(
        (payload, answer),
        (ProbePayload::MissingSuit { polarity: crate::QueryPolarity::Unseen, .. }, ProbeAnswer::SuitMask(0))
    )
}

#[inline]
fn bitmask_jaccard(expected: u8, answered: u8) -> f32 {
    let union = (expected | answered).count_ones();
    if union == 0 {
        1.0
    } else {
        (expected & answered).count_ones() as f32 / union as f32
    }
}

fn sequence_accuracy(expected: &[u8], answered: &[u8]) -> f32 {
    if expected.is_empty() && answered.is_empty() {
        return 1.0;
    }
    if expected.is_empty() || answered.is_empty() {
        return 0.0;
    }

    let mut exp_mask = 0u64;
    for &x in expected {
        if (x as usize) < 64 {
            exp_mask |= 1u64 << x;
        }
    }
    let mut ans_mask = 0u64;
    let mut ans_dedup: Vec<u8> = Vec::with_capacity(answered.len());
    for &x in answered {
        if (x as usize) < 64 {
            let bit = 1u64 << x;
            if (ans_mask & bit) == 0 {
                ans_mask |= bit;
                ans_dedup.push(x);
            }
        }
    }
    let union = (exp_mask | ans_mask).count_ones();
    let jaccard = if union == 0 {
        1.0
    } else {
        (exp_mask & ans_mask).count_ones() as f32 / union as f32
    };

    // Common elements in order of appearance in `expected`
    let common_in_exp: Vec<u8> = expected
        .iter()
        .copied()
        .filter(|x| ans_dedup.contains(x))
        .collect();
    let k = common_in_exp.len();
    let kendall_score = if k <= 1 {
        if k == 1 && expected.len() == 1 && ans_dedup.len() == 1 {
            1.0
        } else {
            0.0
        }
    } else {
        let mut inversions = 0u32;
        for i in 0..k {
            for j in (i + 1)..k {
                let pos_i = ans_dedup.iter().position(|&v| v == common_in_exp[i]).unwrap();
                let pos_j = ans_dedup.iter().position(|&v| v == common_in_exp[j]).unwrap();
                if pos_i > pos_j {
                    inversions += 1;
                }
            }
        }
        let max_inv = (k * (k - 1) / 2) as f32;
        1.0 - (inversions as f32 / max_inv)
    };

    0.5 * jaccard + 0.5 * kendall_score
}

/// Deterministic error classifier (`MEMORY_TRAINING_SPEC.md` §6.2).
pub fn classify_probe_error(
    probe: &ProbeInstance,
    user_answer: Option<&ProbeAnswer>,
    timed_out: bool,
    accuracy_ratio: f32,
) -> ErrorClassification {
    if accuracy_ratio >= 1.0 - 1e-6 {
        return ErrorClassification {
            primary_error: None,
            secondary_errors: Vec::new(),
            suit_detail: None,
            phantom_detail: None,
        };
    }

    if let ProbePayload::Tactical { code, .. } = probe.payload {
        let group = match code {
            1 => 0, 2 | 4 | 5 => 1, 3 => 2, 6 => 3, 7 => 4, _ => 5,
        };
        return ErrorClassification {
            primary_error: (accuracy_ratio < 0.8).then_some(MemoryErrorKind::ALL[group]),
            secondary_errors: Vec::new(),
            suit_detail: None,
            phantom_detail: None,
        };
    }

    let is_empty_timeout =
        user_answer.is_none() || (timed_out && user_answer.is_some_and(|a| unanswered(&probe.payload, a)));
    if is_empty_timeout {
        let mut sec = Vec::new();
        if payload_targets_pig(&probe.payload) {
            sec.push(MemoryErrorKind::MissedPig);
        }
        return ErrorClassification {
            primary_error: Some(MemoryErrorKind::PhantomCardRecall),
            secondary_errors: sec,
            suit_detail: None,
            phantom_detail: Some(PhantomDetail::TimedOutEmpty),
        };
    }

    let ans = user_answer.unwrap();

    match &probe.payload {
        ProbePayload::PassOnCombo { .. } | ProbePayload::CurrentTrickPassLock { .. } => {
            ErrorClassification {
                primary_error: Some(MemoryErrorKind::PassInferenceBlindness),
                secondary_errors: Vec::new(),
                suit_detail: None,
                phantom_detail: None,
            }
        }

        ProbePayload::RelativeOrderPair { card_a, card_b } => {
            let mut sec = Vec::new();
            if rank_of(*card_a) == 12 || rank_of(*card_b) == 12 {
                sec.push(MemoryErrorKind::MissedPig);
            }
            ErrorClassification {
                primary_error: Some(MemoryErrorKind::OrderSequenceError),
                secondary_errors: sec,
                suit_detail: None,
                phantom_detail: None,
            }
        }

        ProbePayload::FinishPlace { .. } | ProbePayload::RemainingPlayers => ErrorClassification {
            primary_error: Some(MemoryErrorKind::OrderSequenceError),
            secondary_errors: Vec::new(),
            suit_detail: None,
            phantom_detail: None,
        },
        ProbePayload::TrickSequence { candidate_chips, .. } => {
            let (ProbeAnswer::OrderedTrickSteps(exp), ProbeAnswer::OrderedTrickSteps(got)) =
                (&probe.expected, ans)
            else {
                return ErrorClassification {
                    primary_error: Some(MemoryErrorKind::OrderSequenceError),
                    secondary_errors: Vec::new(),
                    suit_detail: None,
                    phantom_detail: None,
                };
            };
            let mut exp_sorted = exp.clone();
            exp_sorted.sort_unstable();
            let mut got_sorted = got.clone();
            got_sorted.sort_unstable();
            let touches_pig = candidate_chips.iter().any(|s| match s {
                crate::ledger::TrickStep::Play { combo, .. } => {
                    (combo.mask.0 & tienlen_core::TWOS_MASK) != 0
                }
                _ => false,
            });
            let mut sec = Vec::new();
            if touches_pig {
                sec.push(MemoryErrorKind::MissedPig);
            }
            if exp_sorted == got_sorted {
                ErrorClassification {
                    primary_error: Some(MemoryErrorKind::OrderSequenceError),
                    secondary_errors: sec,
                    suit_detail: None,
                    phantom_detail: None,
                }
            } else {
                sec.push(MemoryErrorKind::OrderSequenceError);
                ErrorClassification {
                    primary_error: Some(MemoryErrorKind::PhantomCardRecall),
                    secondary_errors: sec,
                    suit_detail: None,
                    phantom_detail: None,
                }
            }
        }

        ProbePayload::OwnerAttribution { card_id } => {
            if rank_of(*card_id) == 12 {
                ErrorClassification {
                    primary_error: Some(MemoryErrorKind::MissedPig),
                    secondary_errors: vec![MemoryErrorKind::OwnerAttributionError],
                    suit_detail: None,
                    phantom_detail: None,
                }
            } else {
                ErrorClassification {
                    primary_error: Some(MemoryErrorKind::OwnerAttributionError),
                    secondary_errors: Vec::new(),
                    suit_detail: None,
                    phantom_detail: None,
                }
            }
        }

        ProbePayload::MissingSuit { rank, polarity } => {
            let (ProbeAnswer::SuitMask(exp), ProbeAnswer::SuitMask(got)) = (&probe.expected, ans)
            else {
                return fallback_phantom();
            };
            classify_suit_mask_mismatch(*rank, *polarity, *exp, *got)
        }

        ProbePayload::CardPresenceSet { cards } => {
            let (ProbeAnswer::SubsetMask(exp), ProbeAnswer::SubsetMask(got)) =
                (&probe.expected, ans)
            else {
                return fallback_phantom();
            };
            classify_card_set_mismatch(cards, *exp, *got)
        }

        ProbePayload::UnseenRankCount { rank } => {
            let (ProbeAnswer::Count(exp), ProbeAnswer::Count(got)) = (&probe.expected, ans) else {
                return fallback_phantom();
            };
            let phantom = if *got > *exp {
                Some(PhantomDetail::FalseUnseen)
            } else {
                Some(PhantomDetail::FalsePlayed)
            };
            if *rank == 12 {
                ErrorClassification {
                    primary_error: Some(MemoryErrorKind::MissedPig),
                    secondary_errors: vec![MemoryErrorKind::PhantomCardRecall],
                    suit_detail: None,
                    phantom_detail: phantom,
                }
            } else {
                ErrorClassification {
                    primary_error: Some(MemoryErrorKind::PhantomCardRecall),
                    secondary_errors: Vec::new(),
                    suit_detail: None,
                    phantom_detail: phantom,
                }
            }
        }

        ProbePayload::BombHistory { ask_cutter_seat } => {
            if let (
                ProbeAnswer::BombMaskAndSeat {
                    bomb_kinds_mask: em,
                    cutter_seat: es,
                },
                ProbeAnswer::BombMaskAndSeat {
                    bomb_kinds_mask: am,
                    cutter_seat: as_seat,
                },
            ) = (&probe.expected, ans)
            {
                if em == am && *ask_cutter_seat && es != as_seat {
                    ErrorClassification {
                        primary_error: Some(MemoryErrorKind::OwnerAttributionError),
                        secondary_errors: Vec::new(),
                        suit_detail: None,
                        phantom_detail: None,
                    }
                } else {
                    let mut sec = Vec::new();
                    if *ask_cutter_seat && es != as_seat {
                        sec.push(MemoryErrorKind::OwnerAttributionError);
                    }
                    ErrorClassification {
                        primary_error: Some(MemoryErrorKind::PhantomCardRecall),
                        secondary_errors: sec,
                        suit_detail: None,
                        phantom_detail: Some(if am < em {
                            PhantomDetail::FalseUnseen
                        } else {
                            PhantomDetail::FalsePlayed
                        }),
                    }
                }
            } else {
                fallback_phantom()
            }
        }

        ProbePayload::Tactical { .. }
        | ProbePayload::OpponentCardCount { .. }
        | ProbePayload::CanBeat { .. }
        | ProbePayload::PairOdds { .. }
        | ProbePayload::DeadCardQuad { .. }
        | ProbePayload::DeadCardStraight { .. }
        | ProbePayload::DeadCardConsecutivePairs { .. }
        | ProbePayload::HighestUnseenBoss => {
            let mut sec = Vec::new();
            let is_pig_target = payload_targets_pig(&probe.payload)
                || matches!(probe.expected, ProbeAnswer::CardId(c) if rank_of(c) == 12)
                || matches!(ans, ProbeAnswer::CardId(c) if rank_of(*c) == 12);
            let phantom = match (&probe.expected, ans) {
                (ProbeAnswer::Bool(false), ProbeAnswer::Bool(true)) => {
                    Some(PhantomDetail::FalseUnseen)
                }
                (ProbeAnswer::Bool(true), ProbeAnswer::Bool(false)) => {
                    Some(PhantomDetail::FalsePlayed)
                }
                (ProbeAnswer::Count(e), ProbeAnswer::Count(g)) => Some(if g > e {
                    PhantomDetail::FalseUnseen
                } else {
                    PhantomDetail::FalsePlayed
                }),
                _ => None,
            };
            if is_pig_target {
                sec.push(MemoryErrorKind::PhantomCardRecall);
                ErrorClassification {
                    primary_error: Some(MemoryErrorKind::MissedPig),
                    secondary_errors: sec,
                    suit_detail: None,
                    phantom_detail: phantom,
                }
            } else {
                ErrorClassification {
                    primary_error: Some(MemoryErrorKind::PhantomCardRecall),
                    secondary_errors: sec,
                    suit_detail: None,
                    phantom_detail: phantom,
                }
            }
        }
    }
}

fn classify_suit_mask_mismatch(
    rank: u8,
    polarity: QueryPolarity,
    exp: u8,
    got: u8,
) -> ErrorClassification {
    let missing = exp & !got;
    let extra = got & !exp;
    let diff = missing | extra;

    let suit_detail = if diff != 0 {
        if (diff & 0b1100) == diff {
            Some(SuitConfusionDetail::SameColorRed)
        } else if (diff & 0b0011) == diff {
            Some(SuitConfusionDetail::SameColorBlack)
        } else {
            Some(SuitConfusionDetail::CrossColor)
        }
    } else {
        None
    };

    let phantom_detail = match polarity {
        QueryPolarity::Unseen => {
            if extra != 0 && missing == 0 {
                Some(PhantomDetail::FalseUnseen)
            } else if missing != 0 && extra == 0 {
                Some(PhantomDetail::FalsePlayed)
            } else {
                None
            }
        }
        QueryPolarity::Played => {
            if missing != 0 && extra == 0 {
                Some(PhantomDetail::FalseUnseen)
            } else if extra != 0 && missing == 0 {
                Some(PhantomDetail::FalsePlayed)
            } else {
                None
            }
        }
    };

    let (base_primary, mut sec, base_suit, base_phantom) = if exp.count_ones() == got.count_ones() {
        (
            MemoryErrorKind::SuitConfusion,
            Vec::new(),
            suit_detail,
            None,
        )
    } else if missing != 0 && extra != 0 {
        (
            MemoryErrorKind::SuitConfusion,
            vec![MemoryErrorKind::PhantomCardRecall],
            suit_detail,
            phantom_detail.or(Some(PhantomDetail::FalseUnseen)),
        )
    } else {
        (
            MemoryErrorKind::PhantomCardRecall,
            Vec::new(),
            None,
            phantom_detail,
        )
    };

    if rank == 12 {
        if base_primary != MemoryErrorKind::MissedPig {
            sec.insert(0, base_primary);
        }
        ErrorClassification {
            primary_error: Some(MemoryErrorKind::MissedPig),
            secondary_errors: sec,
            suit_detail: base_suit,
            phantom_detail: base_phantom,
        }
    } else {
        ErrorClassification {
            primary_error: Some(base_primary),
            secondary_errors: sec,
            suit_detail: base_suit,
            phantom_detail: base_phantom,
        }
    }
}

fn classify_card_set_mismatch(cards: &[u8; 4], exp: u8, got: u8) -> ErrorClassification {
    let missing = exp & !got;
    let extra = got & !exp;

    let mut touches_pig = false;
    for (i, &c) in cards.iter().enumerate() {
        let bit = 1u8 << i;
        if ((missing | extra) & bit) != 0 && rank_of(c) == 12 {
            touches_pig = true;
        }
    }

    // Check if any mismatch pair shares the same rank -> SuitConfusion
    let mut suit_detail: Option<SuitConfusionDetail> = None;
    for i in 0..4 {
        if (missing & (1u8 << i)) != 0 {
            for j in 0..4 {
                if (extra & (1u8 << j)) != 0 && rank_of(cards[i]) == rank_of(cards[j]) {
                    let s_mask = (1u8 << suit_of(cards[i])) | (1u8 << suit_of(cards[j]));
                    suit_detail = Some(if (s_mask & 0b1100) == s_mask {
                        SuitConfusionDetail::SameColorRed
                    } else if (s_mask & 0b0011) == s_mask {
                        SuitConfusionDetail::SameColorBlack
                    } else {
                        SuitConfusionDetail::CrossColor
                    });
                }
            }
        }
    }

    let phantom_detail = if missing != 0 && extra == 0 {
        Some(PhantomDetail::FalseUnseen)
    } else if extra != 0 && missing == 0 {
        Some(PhantomDetail::FalsePlayed)
    } else if exp.count_ones() != got.count_ones() {
        Some(if got.count_ones() < exp.count_ones() {
            PhantomDetail::FalseUnseen
        } else {
            PhantomDetail::FalsePlayed
        })
    } else {
        None
    };

    let (primary, mut sec) = if suit_detail.is_some() {
        if exp.count_ones() == got.count_ones() {
            (MemoryErrorKind::SuitConfusion, Vec::new())
        } else {
            (
                MemoryErrorKind::SuitConfusion,
                vec![MemoryErrorKind::PhantomCardRecall],
            )
        }
    } else {
        (MemoryErrorKind::PhantomCardRecall, Vec::new())
    };

    if touches_pig {
        sec.insert(0, primary);
        ErrorClassification {
            primary_error: Some(MemoryErrorKind::MissedPig),
            secondary_errors: sec,
            suit_detail,
            phantom_detail,
        }
    } else {
        ErrorClassification {
            primary_error: Some(primary),
            secondary_errors: sec,
            suit_detail,
            phantom_detail,
        }
    }
}

fn fallback_phantom() -> ErrorClassification {
    ErrorClassification {
        primary_error: Some(MemoryErrorKind::PhantomCardRecall),
        secondary_errors: Vec::new(),
        suit_detail: None,
        phantom_detail: None,
    }
}

fn payload_targets_pig(payload: &ProbePayload) -> bool {
    match payload {
        ProbePayload::MissingSuit { rank, .. }
        | ProbePayload::UnseenRankCount { rank }
        | ProbePayload::DeadCardQuad { rank } => *rank == 12,
        ProbePayload::OwnerAttribution { card_id } => rank_of(*card_id) == 12,
        ProbePayload::CardPresenceSet { cards } => cards.iter().any(|&c| rank_of(c) == 12),
        ProbePayload::RelativeOrderPair { card_a, card_b } => {
            rank_of(*card_a) == 12 || rank_of(*card_b) == 12
        }
        _ => false,
    }
}

/// Records all gameplay & probe events silently during No-Assistance Combat Mode.
#[derive(Clone, Debug)]
pub struct SilentTelemetryRecorder {
    pub timed: bool,
    pub human_seat: PlayerId,
    pub level: MemoryLevel,
    pub assistance_mode: AssistanceMode,
    pub match_seed: u64,
    pub turn_latencies_ms: Vec<(u32, u64)>,
    pub probe_audits: Vec<ProbeAuditRecord>,
}

impl SilentTelemetryRecorder {
    pub fn new(
        human_seat: PlayerId,
        level: MemoryLevel,
        assistance_mode: AssistanceMode,
        match_seed: u64,
    ) -> Self {
        Self {
            human_seat,
            level,
            assistance_mode,
            match_seed,
            timed: true,
            turn_latencies_ms: Vec::new(),
            probe_audits: Vec::new(),
        }
    }

    pub fn record_human_turn_latency(&mut self, event_seq: u32, latency_ms: u64) {
        self.turn_latencies_ms.push((event_seq, latency_ms));
    }

    /// Grades and archives a probe submission silently without returning truth to the Combat UI.
    pub fn record_probe_submission(
        &mut self,
        probe: ProbeInstance,
        user_answer: Option<ProbeAnswer>,
        response_latency_ms: u64,
        timed_out: bool,
    ) {
        let (acc, weighted) =
            score_probe(&probe, user_answer.as_ref(), response_latency_ms, timed_out);
        let class = classify_probe_error(&probe, user_answer.as_ref(), timed_out, acc);
        let phase_bucket = PhaseBucket::from_played_count(probe.played_cards_at_fire);
        let lag = probe
            .fired_at_event_seq
            .saturating_sub(probe.last_relevant_event_seq);
        let lag_bucket = LagBucket::from_lag_events(lag);

        self.probe_audits.push(ProbeAuditRecord {
            probe,
            user_answer,
            timed_out,
            response_latency_ms,
            accuracy_ratio: acc,
            weighted_score: if self.timed { weighted } else { acc },
            phase_bucket,
            lag_bucket,
            primary_error: class.primary_error,
            secondary_errors: class.secondary_errors,
            suit_detail: class.suit_detail,
            phantom_detail: class.phantom_detail,
        });
    }
}

/// Generates post-match forensic breakdown strictly after `PublicPhase::Terminal`.
pub struct ForensicAnalyzer;

impl ForensicAnalyzer {
    pub fn finalize_round(
        recorder: &SilentTelemetryRecorder,
        ledger: &MemoryLedger,
        public: &PublicObservation,
        revealed_hands: Option<[CardMask; 4]>,
    ) -> Result<MatchForensicReport, ForensicError> {
        if public.phase != PublicPhase::Terminal {
            return Err(ForensicError::GameNotTerminal);
        }

        let audits = &recorder.probe_audits;
        let total = audits.len();

        let (raw_acc_pct, weighted_score, median_latency_ms) = if total == 0 {
            (0.0, 0.0, 0)
        } else {
            let sum_acc: f32 = audits.iter().map(|a| a.accuracy_ratio).sum();
            let sum_w: f32 = audits.iter().map(|a| a.weighted_score).sum();
            let mut lats: Vec<u64> = audits.iter().map(|a| a.response_latency_ms).collect();
            lats.sort_unstable();
            let med = lats[lats.len() / 2];
            (
                100.0 * sum_acc / (total as f32),
                (1000.0 * sum_w / total as f32).round() / 10.0,
                med,
            )
        };

        let mut error_counts = [0u16; 6];
        let mut suit_breakdown = [0u16; 3];
        let mut seat_matrix = [[0u16; 4]; 4];

        for a in audits {
            if let Some(pe) = a.primary_error {
                error_counts[pe as usize] = error_counts[pe as usize].saturating_add(1);
            }
            for &se in &a.secondary_errors {
                error_counts[se as usize] = error_counts[se as usize].saturating_add(1);
            }
            if let Some(sd) = a.suit_detail {
                let idx = match sd {
                    SuitConfusionDetail::SameColorRed => 0,
                    SuitConfusionDetail::SameColorBlack => 1,
                    SuitConfusionDetail::CrossColor => 2,
                };
                suit_breakdown[idx] = suit_breakdown[idx].saturating_add(1);
            }
            if let (Some(ProbeAnswer::Seat(true_s)), Some(ProbeAnswer::Seat(ans_s))) =
                (Some(&a.probe.expected), a.user_answer.as_ref())
            {
                let tr = true_s.distance_from(recorder.human_seat) as usize;
                let ar = ans_s.distance_from(recorder.human_seat) as usize;
                seat_matrix[tr][ar] = seat_matrix[tr][ar].saturating_add(1);
            }
        }

        let phase_scores = [
            compute_phase_stats(audits, PhaseBucket::Early),
            compute_phase_stats(audits, PhaseBucket::Mid),
            compute_phase_stats(audits, PhaseBucket::Late),
        ];

        let retention_decay_index = match (phase_scores[0], phase_scores[2]) {
            (Some(early), Some(late)) => Some(late.weighted_score - early.weighted_score),
            _ => None,
        };

        let lag_accuracy = [
            compute_lag_accuracy(audits, LagBucket::Short),
            compute_lag_accuracy(audits, LagBucket::Medium),
            compute_lag_accuracy(audits, LagBucket::Long),
        ];

        let mut notes = Vec::new();
        for a in audits {
            if let Some(err) = a.primary_error {
                let trick_idx = ledger
                    .tricks
                    .iter()
                    .position(|t| {
                        t.steps
                            .iter()
                            .any(|s| s.event_seq() >= a.probe.fired_at_event_seq)
                    })
                    .unwrap_or(ledger.tricks.len().saturating_sub(1))
                    as u16;
                notes.push(TacticalBlindnessNote {
                    event_seq: a.probe.fired_at_event_seq,
                    trick_index: trick_idx,
                    related_error: err,
                    summary: format!(
                        "Event #{}: {:?} on {:?} (acc {:.0}%, {} ms)",
                        a.probe.fired_at_event_seq,
                        err,
                        a.probe.kind,
                        a.accuracy_ratio * 100.0,
                        a.response_latency_ms
                    ),
                });
            }
        }

        if let Some(hands) = revealed_hands {
            // Post-match pass-cap audit over revealed opponent hands
            for pr in ledger.pass_records.iter().take(12) {
                if pr.player == recorder.human_seat || rank_of(pr.facing_combo.high_card) < 9 {
                    continue;
                }
                let opp_left = hands[pr.player.index()];
                let had_2_left = (opp_left.0 & tienlen_core::TWOS_MASK) != 0;
                if !had_2_left {
                    notes.push(TacticalBlindnessNote {
                        event_seq: pr.event_seq,
                        trick_index: pr.trick_index,
                        related_error: MemoryErrorKind::PassInferenceBlindness,
                        summary: format!(
                            "Trick #{}: {} passed on {} with zero 2s remaining in hand.",
                            pr.trick_index + 1,
                            pr.player,
                            card_name(pr.facing_combo.high_card)
                        ),
                    });
                }
            }
        }

        Ok(MatchForensicReport {
            match_seed: recorder.match_seed,
            level: recorder.level,
            assistance_mode: recorder.assistance_mode,
            raw_accuracy_pct: raw_acc_pct,
            latency_weighted_score: weighted_score,
            median_latency_ms,
            timed: recorder.timed,
            grade: if total == 0 {
                ForensicGrade::Unrated
            } else {
                ForensicGrade::from_score(weighted_score)
            },
            error_counts,
            suit_confusion_breakdown: suit_breakdown,
            seat_confusion_matrix: seat_matrix,
            phase_scores,
            retention_decay_index,
            lag_accuracy,
            probe_audits: audits.clone(),
            full_deal_hands: revealed_hands,
            tactical_blindness_notes: notes,
        })
    }
}

fn compute_phase_stats(audits: &[ProbeAuditRecord], bucket: PhaseBucket) -> Option<PhaseStats> {
    let mut matching: Vec<&ProbeAuditRecord> =
        audits.iter().filter(|a| a.phase_bucket == bucket).collect();
    if matching.is_empty() {
        return None;
    }
    let count = matching.len() as u16;
    let sum_acc: f32 = matching.iter().map(|a| a.accuracy_ratio).sum();
    let sum_w: f32 = matching.iter().map(|a| a.weighted_score).sum();
    matching.sort_by_key(|a| a.response_latency_ms);
    let med = matching[matching.len() / 2].response_latency_ms;
    Some(PhaseStats {
        probe_count: count,
        raw_accuracy_pct: 100.0 * sum_acc / (count as f32),
        weighted_score: 100.0 * sum_w / (count as f32),
        median_latency_ms: med,
    })
}

fn compute_lag_accuracy(audits: &[ProbeAuditRecord], bucket: LagBucket) -> Option<f32> {
    let matching: Vec<&ProbeAuditRecord> =
        audits.iter().filter(|a| a.lag_bucket == bucket).collect();
    if matching.is_empty() {
        return None;
    }
    let sum_acc: f32 = matching.iter().map(|a| a.accuracy_ratio).sum();
    Some(100.0 * sum_acc / (matching.len() as f32))
}
