use tienlen_core::Action;

/// Number of tunable hyperparameters in [`AiParams`].
pub const NUM_AI_PARAMS: usize = 16;

/// Three distinct competitive grandmaster playstyles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BotArchetype {
    /// Aggressive lead control, fast hand shedding, urgent blocking, win+EV blend.
    #[default]
    TempoAssassin,
    /// Conservative 2/bomb retention, pass-baiting traps, high cut/over-cut profit.
    ControlTrap,
    /// Pure `DemLa` point-EV maximizer, `Thối`/`Cóng` risk sensitivity, deepest exact solving.
    PredatorEV,
}

impl BotArchetype {
    pub const ALL: [Self; 3] = [Self::TempoAssassin, Self::ControlTrap, Self::PredatorEV];

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TempoAssassin => "TempoAssassin",
            Self::ControlTrap => "ControlTrap",
            Self::PredatorEV => "PredatorEV",
        }
    }
}

/// Search engine branch chosen at the root decision point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SolverKind {
    ForcedWin,
    EndgameAlphaBeta,
    EndgameMaxN,
    Ismcts,
}

/// Root move telemetry for diagnostics and UI post-match analysis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AiRootMoveEval {
    pub action: Action,
    pub visits: u32,
    pub mean_value: f32,
}

/// Deterministic search statistics emitted alongside the selected action.
#[derive(Clone, Debug, PartialEq)]
pub struct AiSearchStats {
    pub iterations: u32,
    pub determinizations: u32,
    pub solver_used: SolverKind,
    pub elapsed_ms: u32,
    pub root_top_moves: Vec<AiRootMoveEval>,
}

/// 16-dimensional hyperparameter vector governing SO-ISMCTS search,
/// prior/rollout heuristics, belief inference, and risk weighting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AiParams {
    /// [0] Availability-adjusted PUCT exploration constant `[0.6, 3.0]`.
    pub c_puct: f32,
    /// [1] First Play Urgency penalty relative to parent value `[0.0, 0.45]`.
    pub fpu_penalty: f32,
    /// [2] Prior softmax temperature `[0.4, 2.5]`.
    pub prior_temp: f32,
    /// [3] Zero-sum win indicator vs EV blend `[0.0, 0.65]`.
    pub win_vs_ev_lambda: f32,
    /// [4] Effective-turn reduction weight `[0.1, 1.5]`.
    pub eff_turn_weight: f32,
    /// [5] Bonus for seizing or maintaining free lead control via Boss `[0.0, 1.2]`.
    pub boss_control_bonus: f32,
    /// [6] Penalty for spending rank-2 cards unnecessarily early `[0.2, 2.5]`.
    pub two_preservation: f32,
    /// [7] Retention / baiting bonus for holding `Quad`/`ConsecutivePairs` bombs `[0.0, 2.0]`.
    pub bomb_trap_bias: f32,
    /// [8] Penalty for breaking structural melds (pairs/straights/bombs) `[0.2, 2.5]`.
    pub split_penalty: f32,
    /// [9] Bias toward shedding longer multi-card combos on free leads `[0.0, 2.0]`.
    pub shed_length_bias: f32,
    /// [10] Aggression to block opponents holding `<= 3` cards `[0.5, 3.0]`.
    pub urgency_block_gain: f32,
    /// [11] Cut threshold / aggression `[0.3, 1.8]`.
    pub cut_ev_threshold: f32,
    /// [12] Fear of getting `Cóng` (shedding early when still at 13 cards) `[0.0, 1.5]`.
    pub cong_fear_weight: f32,
    /// [13] Risk weight to dump `2`s/bombs before an opponent goes out `[0.0, 1.5]`.
    pub thoi_risk_weight: f32,
    /// [14] Voluntary pass / sandbagging bias `[-0.5, 1.2]`.
    pub pass_sandbag_bias: f32,
    /// [15] Gibbs inverse temperature on Bayesian log-odds `[0.6, 1.6]`.
    pub gibbs_temp: f32,
}

pub const PARAM_BOUNDS: [(f32, f32); NUM_AI_PARAMS] = [
    (0.60, 3.00),  // 0: c_puct
    (0.00, 0.45),  // 1: fpu_penalty
    (0.40, 2.50),  // 2: prior_temp
    (0.00, 0.65),  // 3: win_vs_ev_lambda
    (0.10, 1.50),  // 4: eff_turn_weight
    (0.00, 1.20),  // 5: boss_control_bonus
    (0.20, 2.50),  // 6: two_preservation
    (0.00, 2.00),  // 7: bomb_trap_bias
    (0.20, 2.50),  // 8: split_penalty
    (0.00, 2.00),  // 9: shed_length_bias
    (0.50, 3.00),  // 10: urgency_block_gain
    (0.30, 1.80),  // 11: cut_ev_threshold
    (0.00, 1.50),  // 12: cong_fear_weight
    (0.00, 1.50),  // 13: thoi_risk_weight
    (-0.50, 1.20), // 14: pass_sandbag_bias
    (0.60, 1.60),  // 15: gibbs_temp
];

impl AiParams {
    /// Returns the self-play optimized grandmaster parameter vector (127,680 CEM + CRN-SPSA games).
    pub const fn for_style(style: BotArchetype) -> Self {
        match style {
            BotArchetype::TempoAssassin => Self {
                c_puct: 1.4420704,
                fpu_penalty: 0.18804494,
                prior_temp: 0.60531616,
                win_vs_ev_lambda: 0.4652322,
                eff_turn_weight: 1.4327904,
                boss_control_bonus: 0.579607,
                two_preservation: 1.1808921,
                bomb_trap_bias: 0.31522638,
                split_penalty: 1.5381829,
                shed_length_bias: 1.1076849,
                urgency_block_gain: 1.5934367,
                cut_ev_threshold: 1.4958273,
                cong_fear_weight: 1.3324258,
                thoi_risk_weight: 1.3199949,
                pass_sandbag_bias: -0.272108,
                gibbs_temp: 0.9014854,
            },
            BotArchetype::ControlTrap => Self {
                c_puct: 2.4067008,
                fpu_penalty: 0.11701925,
                prior_temp: 0.78054327,
                win_vs_ev_lambda: 0.17161655,
                eff_turn_weight: 1.246923,
                boss_control_bonus: 1.0719649,
                two_preservation: 1.3000000,
                bomb_trap_bias: 1.696662,
                split_penalty: 0.9397305,
                shed_length_bias: 0.33716065,
                urgency_block_gain: 1.838476,
                cut_ev_threshold: 0.74173313,
                cong_fear_weight: 0.11796626,
                thoi_risk_weight: 0.96523833,
                pass_sandbag_bias: 0.2500000,
                gibbs_temp: 1.2960358,
            },
            BotArchetype::PredatorEV => Self {
                c_puct: 1.4335457,
                fpu_penalty: 0.041669875,
                prior_temp: 0.4000000,
                win_vs_ev_lambda: 0.25,
                eff_turn_weight: 1.1917261,
                boss_control_bonus: 0.77278316,
                two_preservation: 0.968191,
                bomb_trap_bias: 0.8138996,
                split_penalty: 0.31524888,
                shed_length_bias: 0.30353504,
                urgency_block_gain: 2.4509983,
                cut_ev_threshold: 0.6291204,
                cong_fear_weight: 0.9916547,
                thoi_risk_weight: 0.60769385,
                pass_sandbag_bias: -0.38746518,
                gibbs_temp: 1.3377312,
            },
        }
    }

    pub const fn to_array(&self) -> [f32; NUM_AI_PARAMS] {
        [
            self.c_puct,
            self.fpu_penalty,
            self.prior_temp,
            self.win_vs_ev_lambda,
            self.eff_turn_weight,
            self.boss_control_bonus,
            self.two_preservation,
            self.bomb_trap_bias,
            self.split_penalty,
            self.shed_length_bias,
            self.urgency_block_gain,
            self.cut_ev_threshold,
            self.cong_fear_weight,
            self.thoi_risk_weight,
            self.pass_sandbag_bias,
            self.gibbs_temp,
        ]
    }

    pub fn from_array(v: [f32; NUM_AI_PARAMS]) -> Self {
        let mut c = [0.0f32; NUM_AI_PARAMS];
        for i in 0..NUM_AI_PARAMS {
            let (lo, hi) = PARAM_BOUNDS[i];
            c[i] = v[i].clamp(lo, hi);
        }
        Self {
            c_puct: c[0],
            fpu_penalty: c[1],
            prior_temp: c[2],
            win_vs_ev_lambda: c[3],
            eff_turn_weight: c[4],
            boss_control_bonus: c[5],
            two_preservation: c[6],
            bomb_trap_bias: c[7],
            split_penalty: c[8],
            shed_length_bias: c[9],
            urgency_block_gain: c[10],
            cut_ev_threshold: c[11],
            cong_fear_weight: c[12],
            thoi_risk_weight: c[13],
            pass_sandbag_bias: c[14],
            gibbs_temp: c[15],
        }
    }

    /// Clamps parameters onto each tactical archetype's manifold so SPSA/CEM never collapses
    /// the three distinct styles into a single homogenized strategy.
    pub fn clamp_for_style(mut v: [f32; NUM_AI_PARAMS], style: BotArchetype) -> Self {
        for i in 0..NUM_AI_PARAMS {
            let (lo, hi) = PARAM_BOUNDS[i];
            v[i] = v[i].clamp(lo, hi);
        }
        match style {
            BotArchetype::TempoAssassin => {
                v[3] = v[3].clamp(0.30, 0.65);
                v[7] = v[7].clamp(0.00, 0.45);
                v[9] = v[9].clamp(1.10, 2.00);
                v[14] = v[14].clamp(-0.50, 0.15);
            }
            BotArchetype::ControlTrap => {
                v[3] = v[3].clamp(0.05, 0.35);
                v[6] = v[6].clamp(1.30, 2.50);
                v[7] = v[7].clamp(1.00, 2.00);
                v[14] = v[14].clamp(0.25, 1.20);
            }
            BotArchetype::PredatorEV => {
                v[3] = 0.0;
                v[10] = v[10].clamp(1.40, 3.00);
                v[11] = v[11].clamp(0.30, 1.10);
            }
        }
        Self::from_array(v)
    }
}

/// Complete configuration for a `MasterAi` instance.
#[derive(Clone, Debug, PartialEq)]
pub struct AiConfig {
    pub style: BotArchetype,
    pub params: AiParams,
    /// Number of SO-ISMCTS tree iterations per decision.
    pub iterations: u32,
    /// Number of determinized worlds sampled in root Endgame Solver.
    pub endgame_determinizations: u32,
    /// Deterministic internal RNG seed (XORed with public observation hash).
    pub seed: u64,
    pub use_endgame_solver: bool,
    pub use_belief_inference: bool,
    /// Maximum total remaining cards across table + my hand to trigger exact root Endgame Solver.
    pub endgame_card_threshold: u8,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self::master(BotArchetype::PredatorEV, 1)
    }
}

impl AiConfig {
    pub fn master(style: BotArchetype, seed: u64) -> Self {
        Self {
            style,
            params: AiParams::for_style(style),
            iterations: 900,
            endgame_determinizations: 24,
            seed,
            use_endgame_solver: true,
            use_belief_inference: true,
            endgame_card_threshold: 14,
        }
    }

    pub fn fast(style: BotArchetype, seed: u64) -> Self {
        Self {
            style,
            params: AiParams::for_style(style),
            iterations: 320,
            endgame_determinizations: 12,
            seed,
            use_endgame_solver: true,
            use_belief_inference: true,
            endgame_card_threshold: 14,
        }
    }

    pub fn deep(style: BotArchetype, seed: u64) -> Self {
        Self {
            style,
            params: AiParams::for_style(style),
            iterations: 1800,
            endgame_determinizations: 32,
            seed,
            use_endgame_solver: true,
            use_belief_inference: true,
            endgame_card_threshold: 15,
        }
    }
}
