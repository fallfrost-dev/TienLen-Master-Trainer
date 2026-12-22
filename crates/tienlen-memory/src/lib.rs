#![forbid(unsafe_code)]

//! 5-level Memory Training Engine, stochastic recall probes, No-Assistance Combat Mode,
//! post-match forensic breakdown, error taxonomy, and adaptive weakness-targeted drills.
//!
//! Strictly adheres to `docs/MEMORY_TRAINING_SPEC.md` and `docs/RULES_SPEC.md`.

pub mod drills;
pub mod forensics;
pub mod ledger;
pub mod levels;
pub mod probes;
mod strategy;

pub use drills::{
    find_drill_deal, AdaptiveDrillScheduler, DrillArchetype, DrillDealResult, LevelMasteryStats,
    ProgressionRecommendation, UserMemoryProfile, EMA_ALPHA, MAX_DRILL_FILTER_ATTEMPTS,
};
pub use forensics::{
    classify_probe_error, score_probe, ErrorClassification, ForensicAnalyzer, ForensicError,
    ForensicGrade, LagBucket, MatchForensicReport, MemoryErrorKind, PhantomDetail, PhaseBucket,
    PhaseStats, ProbeAuditRecord, SilentTelemetryRecorder, SuitConfusionDetail,
    TacticalBlindnessNote,
};
pub use ledger::{
    BombRecord, LiveMemoryInput, MemoryLedger, PassObservationRecord, TrickRecord, TrickStep,
};
pub use levels::{
    AssistanceMode, CombatHudContract, ContractViolation, HandVisibilityInProbe, LevelFocusSpec,
    MemoryConfig, MemoryLevel, OpponentCardDisplay, ProbeCadence, ProbeFeedbackTiming,
    TimerPolicy, HIGH_TIER_MASK, JACK_TO_TWO_MASK, LOW_TIER_MASK, MID_HIGH_MASK,
};
pub use probes::{
    base_level_probe_weight, compute_probe_weight, ProbeAnswer, ProbeDecision, ProbeInstance,
    ProbeKind, ProbePayload, ProbeScheduler, QueryPolarity, TriggerWindow,
};

use tienlen_core::{CardMask, PlayerId, PublicObservation};

/// Unified stateful session orchestrating `MemoryLedger`, `ProbeScheduler`,
/// and `SilentTelemetryRecorder` under the zero-cheat `LiveMemoryInput` contract.
#[derive(Clone, Debug)]
pub struct MemoryEngine {
    pub config: MemoryConfig,
    pub ledger: MemoryLedger,
    pub scheduler: ProbeScheduler,
    pub recorder: SilentTelemetryRecorder,
}

impl MemoryEngine {
    /// Initializes a memory training session after validating `CombatHudContract`.
    pub fn new(
        config: MemoryConfig,
        human_seat: PlayerId,
        my_hand: CardMask,
    ) -> Result<Self, ContractViolation> {
        config
            .hud_contract
            .validate_for_mode(config.assistance_mode)?;
        Ok(Self {
            config,
            ledger: MemoryLedger::new(human_seat, my_hand),
            scheduler: ProbeScheduler::new(config),
            recorder: SilentTelemetryRecorder {
                timed: matches!(config.timer_policy, TimerPolicy::StrictTimed { .. }),
                ..SilentTelemetryRecorder::new(
                    human_seat,
                    config.level,
                    config.assistance_mode,
                    config.match_seed,
                )
            },
        })
    }

    /// Ingests strictly public state & human hand, and returns any triggered recall probe.
    pub fn step(
        &mut self,
        input: &LiveMemoryInput<'_>,
        profile: Option<&UserMemoryProfile>,
    ) -> ProbeDecision {
        let newly_ingested = self.ledger.sync(input);
        self.scheduler
            .evaluate(&self.ledger, input.public, newly_ingested, profile)
    }

    /// Records a submitted or timed-out probe silently for post-match forensic grading.
    pub fn submit_probe(
        &mut self,
        probe: ProbeInstance,
        user_answer: Option<ProbeAnswer>,
        response_latency_ms: u64,
        timed_out: bool,
    ) {
        self.recorder
            .record_probe_submission(probe, user_answer, response_latency_ms, timed_out);
    }

    /// Produces the post-match `MatchForensicReport` strictly after `PublicPhase::Terminal`.
    pub fn finalize_round(
        &self,
        public: &PublicObservation,
        revealed_hands: Option<[CardMask; 4]>,
    ) -> Result<MatchForensicReport, ForensicError> {
        ForensicAnalyzer::finalize_round(&self.recorder, &self.ledger, public, revealed_hands)
    }
}
