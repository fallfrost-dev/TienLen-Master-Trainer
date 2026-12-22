use tienlen_core::{CardMask, FULL_DECK_MASK, TWOS_MASK};

/// High rank tier (`Q, K, A, 2` — ranks `9..=12`, 16 cards).
pub const HIGH_TIER_MASK: u64 = 0x000F_FFF0_0000_0000;

/// Exact-suit tier for Level 3 (`J, Q, K, A, 2` — ranks `8..=12`, 20 cards).
pub const JACK_TO_TWO_MASK: u64 = 0x000F_FFFF_0000_0000;

/// Mid-high tier (`9..=2` — ranks `6..=12`, 28 cards).
pub const MID_HIGH_MASK: u64 = 0x000F_FFFF_FF00_0000;

/// Low rank tier (`3..=8` — ranks `0..=5`, 24 cards).
pub const LOW_TIER_MASK: u64 = 0x0000_0000_00FF_FFFF;

/// Progressive cognitive memory training levels (`L1` through `L5`).
///
/// NOTE: Bot AI strength MUST remain 100% max Master AI across ALL 5 levels.
/// Only cognitive tracking requirements, probe targets, and timing budgets scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum MemoryLevel {
    L1PigsAndBombs = 1,
    L2HighTier = 2,
    L3MidHighInference = 3,
    L4Full52Presence = 4,
    L5Grandmaster = 5,
}

impl MemoryLevel {
    pub const ALL: [MemoryLevel; 5] = [
        MemoryLevel::L1PigsAndBombs,
        MemoryLevel::L2HighTier,
        MemoryLevel::L3MidHighInference,
        MemoryLevel::L4Full52Presence,
        MemoryLevel::L5Grandmaster,
    ];

    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::L1PigsAndBombs),
            2 => Some(Self::L2HighTier),
            3 => Some(Self::L3MidHighInference),
            4 => Some(Self::L4Full52Presence),
            5 => Some(Self::L5Grandmaster),
            _ => None,
        }
    }

    #[inline]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    #[inline]
    pub const fn index(self) -> usize {
        (self as u8 - 1) as usize
    }

    #[inline]
    pub const fn next(self) -> Option<Self> {
        Self::from_u8(self as u8 + 1)
    }

    /// Returns the cognitive tracking specification for this level.
    #[inline]
    pub const fn focus_spec(self) -> LevelFocusSpec {
        match self {
            Self::L1PigsAndBombs => LevelFocusSpec {
                level: self,
                presence_mask: CardMask(TWOS_MASK),
                exact_suit_mask: CardMask(TWOS_MASK),
                owner_attribution_mask: CardMask::EMPTY,
                enables_dead_card_inference: false,
                enables_pass_inference: false,
                enables_sequence_reconstruction: false,
                difficulty_weight: 1.00,
            },
            Self::L2HighTier => LevelFocusSpec {
                level: self,
                presence_mask: CardMask(HIGH_TIER_MASK),
                exact_suit_mask: CardMask(HIGH_TIER_MASK),
                owner_attribution_mask: CardMask(HIGH_TIER_MASK),
                enables_dead_card_inference: false,
                enables_pass_inference: false,
                enables_sequence_reconstruction: false,
                difficulty_weight: 1.25,
            },
            Self::L3MidHighInference => LevelFocusSpec {
                level: self,
                presence_mask: CardMask(MID_HIGH_MASK),
                exact_suit_mask: CardMask(JACK_TO_TWO_MASK),
                owner_attribution_mask: CardMask(JACK_TO_TWO_MASK),
                enables_dead_card_inference: true,
                enables_pass_inference: true,
                enables_sequence_reconstruction: false,
                difficulty_weight: 1.55,
            },
            Self::L4Full52Presence => LevelFocusSpec {
                level: self,
                presence_mask: CardMask(FULL_DECK_MASK),
                exact_suit_mask: CardMask(FULL_DECK_MASK),
                owner_attribution_mask: CardMask(JACK_TO_TWO_MASK),
                enables_dead_card_inference: true,
                enables_pass_inference: true,
                enables_sequence_reconstruction: false,
                difficulty_weight: 1.85,
            },
            Self::L5Grandmaster => LevelFocusSpec {
                level: self,
                presence_mask: CardMask(FULL_DECK_MASK),
                exact_suit_mask: CardMask(FULL_DECK_MASK),
                owner_attribution_mask: CardMask(FULL_DECK_MASK),
                enables_dead_card_inference: true,
                enables_pass_inference: true,
                enables_sequence_reconstruction: true,
                difficulty_weight: 2.25,
            },
        }
    }
}

/// Cognitive scope projection for a `MemoryLevel`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelFocusSpec {
    pub level: MemoryLevel,
    /// Cards whose played/unseen status is actively probed at this level.
    pub presence_mask: CardMask,
    /// Cards requiring exact suit tracking (vs rank-count tracking).
    pub exact_suit_mask: CardMask,
    /// Cards requiring exact player owner attribution when played.
    pub owner_attribution_mask: CardMask,
    /// Enables Combo / Straight / Quad dead-card impossibility probes.
    pub enables_dead_card_inference: bool,
    /// Enables Pass-signal cap & pass-lock probes.
    pub enables_pass_inference: bool,
    /// Enables chronological trick & turn sequence reconstruction.
    pub enables_sequence_reconstruction: bool,
    /// Base probe difficulty multiplier for session score normalization.
    pub difficulty_weight: f32,
}

/// Combat and drill UI assistance posture ("Thực chiến không trợ giúp").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AssistanceMode {
    /// Full competitive realism: physical card stack visual only, zero numeric helpers.
    CombatStandard,
    /// Hardcore blind mode: uncountable blank opponent card backs, rapid trick clear.
    CombatProBlind,
    /// Drill / focused mode (allows immediate post-probe correction if configured, never HUD counters).
    DrillFocused,
}

/// How opponent remaining hands are rendered in the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OpponentCardDisplay {
    /// Fanned card-back visual matching physical card stack thickness; NO numeric badge.
    PhysicalStackOnly,
    /// Single fixed blank card-back icon per active opponent; zero stack-size cue.
    BlankHiddenStack,
}

/// When probe grading and forgotten-card truth are shown to the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProbeFeedbackTiming {
    /// Shows only "Recorded (XXX ms)" mid-match. Grading & truth deferred until Terminal.
    DeferredPostMatch,
    /// Shows immediate truth after probe submission (allowed ONLY in DrillFocused).
    ImmediateCorrection,
}

/// Controls visibility of the human player's own hand while a probe modal is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HandVisibilityInProbe {
    /// Human hand stays visible (matching physical table play), while table/trick are veiled.
    RealisticVisible,
    /// Even human hand is veiled behind the probe curtain.
    StrictBlind,
}

/// In-game probe cadence preset controlling guardrails and hazard base rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProbeCadence {
    Light,
    Standard,
    Intensive,
}

impl ProbeCadence {
    #[inline]
    pub const fn min_events_from_start(self) -> u32 {
        4
    }

    #[inline]
    pub const fn min_cooldown_events(self) -> u32 {
        match self {
            Self::Light => 9,
            Self::Standard => 7,
            Self::Intensive => 5,
        }
    }

    #[inline]
    pub const fn max_probes_per_round(self) -> u16 {
        match self {
            Self::Light => 2,
            Self::Standard => 3,
            Self::Intensive => 5,
        }
    }

    #[inline]
    pub const fn base_rate(self) -> f32 {
        match self {
            Self::Light => 0.18,
            Self::Standard => 0.28,
            Self::Intensive => 0.42,
        }
    }
}

/// Timer enforcement policy for active recall probes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimerPolicy {
    /// Timed interrupt: auto-submits current selection on expiration.
    StrictTimed { auto_submit_on_expire: bool },
    /// Measures latency silently without auto-failing on expiration.
    UntimedPractice,
}

/// Violation returned when a `CombatHudContract` breaches zero-assistance rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContractViolation {
    HudCardCountersForbiddenInCombat,
    PlayedCardLogForbiddenInCombat,
    LiveMemoryTrackerForbiddenInCombat,
    CountHintBadgesForbiddenInCombat,
    PassOrBombBadgesForbiddenInCombat,
    ImmediateFeedbackForbiddenInCombat,
    ProBlindRequiresBlankHiddenStack,
}

/// Explicit UI & telemetry visibility contract enforced during play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CombatHudContract {
    pub show_hud_card_counters: bool,
    pub show_played_card_log: bool,
    pub show_live_memory_tracker: bool,
    pub show_count_hint_badges: bool,
    pub show_pass_or_bomb_badges: bool,
    pub opponent_display: OpponentCardDisplay,
    pub trick_clear_delay_ms: Option<u32>,
    pub strict_blind_probe_hand: bool,
    pub probe_feedback: ProbeFeedbackTiming,
}

impl CombatHudContract {
    /// Constructs the canonical contract for a given `AssistanceMode`.
    pub const fn for_mode(mode: AssistanceMode) -> Self {
        match mode {
            AssistanceMode::CombatStandard => Self {
                show_hud_card_counters: false,
                show_played_card_log: false,
                show_live_memory_tracker: false,
                show_count_hint_badges: false,
                show_pass_or_bomb_badges: false,
                opponent_display: OpponentCardDisplay::PhysicalStackOnly,
                trick_clear_delay_ms: None,
                strict_blind_probe_hand: false,
                probe_feedback: ProbeFeedbackTiming::DeferredPostMatch,
            },
            AssistanceMode::CombatProBlind => Self {
                show_hud_card_counters: false,
                show_played_card_log: false,
                show_live_memory_tracker: false,
                show_count_hint_badges: false,
                show_pass_or_bomb_badges: false,
                opponent_display: OpponentCardDisplay::BlankHiddenStack,
                trick_clear_delay_ms: Some(1200),
                strict_blind_probe_hand: true,
                probe_feedback: ProbeFeedbackTiming::DeferredPostMatch,
            },
            AssistanceMode::DrillFocused => Self {
                show_hud_card_counters: false,
                show_played_card_log: false,
                show_live_memory_tracker: false,
                show_count_hint_badges: false,
                show_pass_or_bomb_badges: false,
                opponent_display: OpponentCardDisplay::PhysicalStackOnly,
                trick_clear_delay_ms: None,
                strict_blind_probe_hand: false,
                probe_feedback: ProbeFeedbackTiming::ImmediateCorrection,
            },
        }
    }

    /// Validates that zero-assistance invariants hold for `mode`.
    pub const fn validate_for_mode(&self, mode: AssistanceMode) -> Result<(), ContractViolation> {
        match mode {
            AssistanceMode::CombatStandard | AssistanceMode::CombatProBlind => {
                if self.show_hud_card_counters {
                    return Err(ContractViolation::HudCardCountersForbiddenInCombat);
                }
                if self.show_played_card_log {
                    return Err(ContractViolation::PlayedCardLogForbiddenInCombat);
                }
                if self.show_live_memory_tracker {
                    return Err(ContractViolation::LiveMemoryTrackerForbiddenInCombat);
                }
                if self.show_count_hint_badges {
                    return Err(ContractViolation::CountHintBadgesForbiddenInCombat);
                }
                if self.show_pass_or_bomb_badges {
                    return Err(ContractViolation::PassOrBombBadgesForbiddenInCombat);
                }
                if matches!(self.probe_feedback, ProbeFeedbackTiming::ImmediateCorrection) {
                    return Err(ContractViolation::ImmediateFeedbackForbiddenInCombat);
                }
                if matches!(mode, AssistanceMode::CombatProBlind)
                    && !matches!(self.opponent_display, OpponentCardDisplay::BlankHiddenStack)
                {
                    return Err(ContractViolation::ProBlindRequiresBlankHiddenStack);
                }
                Ok(())
            }
            AssistanceMode::DrillFocused => {
                if self.show_hud_card_counters {
                    return Err(ContractViolation::HudCardCountersForbiddenInCombat);
                }
                if self.show_played_card_log {
                    return Err(ContractViolation::PlayedCardLogForbiddenInCombat);
                }
                if self.show_live_memory_tracker {
                    return Err(ContractViolation::LiveMemoryTrackerForbiddenInCombat);
                }
                Ok(())
            }
        }
    }
}

/// Top-level memory training configuration (strictly isolated from `tienlen-ai`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MemoryConfig {
    pub exact_recall: bool,
    pub level: MemoryLevel,
    pub assistance_mode: AssistanceMode,
    pub hud_contract: CombatHudContract,
    pub cadence: ProbeCadence,
    pub timer_policy: TimerPolicy,
    pub hand_visibility_in_probe: HandVisibilityInProbe,
    pub match_seed: u64,
}

impl MemoryConfig {
    pub const fn combat_default(level: MemoryLevel, match_seed: u64) -> Self {
        Self {
            exact_recall: false,
            level,
            assistance_mode: AssistanceMode::CombatStandard,
            hud_contract: CombatHudContract::for_mode(AssistanceMode::CombatStandard),
            cadence: ProbeCadence::Standard,
            timer_policy: TimerPolicy::StrictTimed {
                auto_submit_on_expire: true,
            },
            hand_visibility_in_probe: HandVisibilityInProbe::RealisticVisible,
            match_seed,
        }
    }

    pub const fn combat_pro_blind(level: MemoryLevel, match_seed: u64) -> Self {
        Self {
            exact_recall: false,
            level,
            assistance_mode: AssistanceMode::CombatProBlind,
            hud_contract: CombatHudContract::for_mode(AssistanceMode::CombatProBlind),
            cadence: ProbeCadence::Standard,
            timer_policy: TimerPolicy::StrictTimed {
                auto_submit_on_expire: true,
            },
            hand_visibility_in_probe: HandVisibilityInProbe::StrictBlind,
            match_seed,
        }
    }

    pub const fn drill_default(level: MemoryLevel, match_seed: u64) -> Self {
        Self {
            exact_recall: false,
            level,
            assistance_mode: AssistanceMode::DrillFocused,
            hud_contract: CombatHudContract::for_mode(AssistanceMode::DrillFocused),
            cadence: ProbeCadence::Intensive,
            timer_policy: TimerPolicy::StrictTimed {
                auto_submit_on_expire: true,
            },
            hand_visibility_in_probe: HandVisibilityInProbe::RealisticVisible,
            match_seed,
        }
    }
}
