#![forbid(unsafe_code)]

//! Master AI Engine for Tiến Lên Miền Nam.
//!
//! Strictly obeys the anti-cheat `AiView` / `PublicObservation` boundary:
//! zero access to `GameState` internals, RNG seeds, or opponents' private cards.

pub mod baselines;
pub mod belief;
pub mod behavior;
pub mod decomp;
pub mod endgame;
pub mod ismcts;
pub mod params;
pub mod review;
pub mod sim;
mod threat;

pub use baselines::{
    pick_heuristic_view_action, FlatPimcBot, GreedyLowestBot, HeuristicDecompBot, RandomBot,
    UntunedIsmctsBot,
};
pub use belief::BeliefModel;
pub use decomp::{
    analyze_hand, collapse_canonical_moves, find_guaranteed_win, is_strict_boss,
    is_trick_unbeatable, HandAnalysis,
};
pub use endgame::{solve_root_endgame, EndgameSolver};
pub use ismcts::{hash_ai_view, MasterAi};
pub use params::{
    AiConfig, AiParams, AiRootMoveEval, AiSearchStats, BotArchetype, SolverKind, NUM_AI_PARAMS,
    PARAM_BOUNDS,
};
pub use sim::SimState;
