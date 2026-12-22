//! Review uses only a player's pre-move view. Common random worlds let us
//! compare an arbitrary legal move, even one pruned from the search tree.
use crate::{
    analyze_hand, hash_ai_view, ismcts::pick_heuristic_rollout_move, AiConfig, BeliefModel,
    BotArchetype, MasterAi, SimState,
};
use tienlen_core::{
    is_cut, Action, AiView, CardMask, MoveList, PackedMove, Xoshiro256PlusPlus, TWOS_MASK,
};

#[derive(Debug, Clone, Copy)]
pub enum ReasonCode {
    BrokeComboIncreasedTurns,
    FailedGatekeeping,
    ExposedPigToBombRisk,
    MissedTempoSteal,
    MissedPigDumpRiskThoi,
    FailedAntiCong,
    WastedHighControlCard,
    LowerExpectedScore,
}

#[derive(Clone)]
pub struct Assessment {
    pub best: Action,
    pub loss: f32,
    pub wins: [f32; 2],
    pub reasons: Vec<ReasonCode>,
    pub before: u8,
    pub after: u8,
    pub next: usize,
    pub bomb_prob: f32,
    pub deep: bool,
}

impl Assessment {
    pub fn severity(&self) -> &'static str {
        if !self.deep || self.loss < 0.4 {
            "Good"
        } else if self.loss < 0.8 {
            "Inaccuracy"
        } else if self.loss < 1.4 {
            "Mistake"
        } else {
            "Blunder"
        }
    }
}

fn playout(
    mut sim: SimState,
    first: Action,
    cfg: &AiConfig,
    moves: &mut MoveList,
) -> (i32, bool, bool) {
    let me = sim.current_turn;
    sim.step_packed(PackedMove::from_action(first));
    let mut cut = false;
    while !sim.is_terminal() {
        sim.legal_moves_into(moves);
        let m = pick_heuristic_rollout_move(
            &sim,
            sim.current_turn,
            moves.as_slice(),
            &cfg.params,
            cfg.style,
            true,
        );
        if sim.trick_active
            && sim.trick_last_player == me
            && m.to_combo()
                .is_some_and(|c| is_cut(c, Some(sim.trick_combo)))
        {
            if let Action::Play(played) = first {
                cut |= sim.trick_combo == played;
            }
        }
        sim.step_packed(m);
    }
    (
        sim.final_scores[me as usize],
        sim.finished_order[0] == me,
        cut,
    )
}

pub fn assess(view: &AiView, played: Action, belief: &BeliefModel, deep: bool) -> Assessment {
    let mut cfg = AiConfig::master(BotArchetype::PredatorEV, 0xA1_2026);
    if !deep {
        cfg.iterations = 350;
        cfg.endgame_determinizations = 12;
    }
    let candidate = MasterAi::new(cfg.clone()).choose_action_with_stats(view).0;
    let me = view.viewer.index();
    let counts = view.public.hand_counts;
    let next = (1..4)
        .map(|d| (d + me) % 4)
        .find(|&i| {
            counts[i] > 0
                && view
                    .public
                    .current_trick
                    .is_none_or(|t| t.passed_mask & (1 << i) == 0)
        })
        .unwrap_or(me);
    let mut a = Assessment {
        best: candidate,
        loss: 0.,
        wins: [0.; 2],
        reasons: vec![],
        before: 0,
        after: 0,
        next,
        bomb_prob: 0.,
        deep,
    };
    // No alternative needs comparison in the preliminary scan.
    if !deep && candidate == played {
        return a;
    }
    let mut rng = Xoshiro256PlusPlus::from_seed(hash_ai_view(view) ^ 0xE771);
    let mut moves = MoveList::new();
    let n = if deep { 384 } else { 64 };
    let mut delta = 0;
    for _ in 0..n {
        let state = SimState::from_view(view, belief.sample_determinization(&mut rng));
        let actual = playout(state, played, &cfg, &mut moves);
        let best = if candidate == played {
            actual
        } else {
            playout(state, candidate, &cfg, &mut moves)
        };
        delta += best.0 - actual.0;
        a.wins[0] += best.1 as u8 as f32;
        a.wins[1] += actual.1 as u8 as f32;
        a.bomb_prob += actual.2 as u8 as f32;
    }
    a.bomb_prob /= n as f32;
    a.wins = a.wins.map(|x| x / n as f32);
    if delta <= 0 {
        a.best = played;
        a.wins[0] = a.wins[1];
        return a;
    }
    a.loss = delta as f32 / n as f32;
    if a.severity() == "Good" {
        return a;
    }
    let mask = |act| PackedMove::from_action(act).mask().0;
    let turns = |act| {
        analyze_hand(
            CardMask(view.my_hand.0 & !mask(act)),
            belief.unseen_mask,
            (1..4).map(|d| counts[(me + d) % 4]).max().unwrap_or(0),
            3,
            &view.public.config,
        )
        .raw_turns
    };
    a.before = turns(Action::Pass);
    a.after = turns(played) + u8::from(mask(played) != 0);
    let pass = mask(played) == 0;
    let pig = mask(played) & TWOS_MASK != 0;
    use ReasonCode::*;
    if counts[me] == 13 && pass && mask(candidate) != 0 {
        a.reasons.push(FailedAntiCong);
    }
    if pig && a.bomb_prob > 0.1 && mask(candidate) & TWOS_MASK == 0 {
        a.reasons.push(ExposedPigToBombRisk);
    }
    if next != me
        && counts[next] <= 2
        && (pass || mask(played).count_ones() == u32::from(counts[next]))
        && mask(candidate) != 0
    {
        a.reasons.push(FailedGatekeeping);
    }
    if !pig && mask(candidate) & TWOS_MASK != 0 && counts.into_iter().any(|n| (1..=4).contains(&n))
    {
        a.reasons.push(MissedPigDumpRiskThoi);
    }
    if !pass && a.after > a.before && a.after > turns(candidate) + u8::from(mask(candidate) != 0) {
        a.reasons.push(BrokeComboIncreasedTurns);
    }
    if pass && mask(candidate) != 0 && view.public.current_trick.is_some() {
        a.reasons.push(MissedTempoSteal);
    }
    if mask(played) >> 44 != 0 && mask(candidate) >> 44 == 0 {
        a.reasons.push(WastedHighControlCard);
    }
    if a.reasons.is_empty() {
        a.reasons.push(LowerExpectedScore);
    }
    a.reasons.truncate(2);
    a
}

#[test]
fn only_master_confirmation_gets_an_error_label() {
    let mut a = Assessment {
        best: Action::Pass,
        loss: 2.,
        wins: [0.; 2],
        reasons: vec![],
        before: 0,
        after: 0,
        next: 0,
        bomb_prob: 0.,
        deep: false,
    };
    assert_eq!(a.severity(), "Good");
    a.deep = true;
    for (loss, label) in [
        (0.399, "Good"),
        (0.4, "Inaccuracy"),
        (0.8, "Mistake"),
        (1.4, "Blunder"),
    ] {
        a.loss = loss;
        assert_eq!(a.severity(), label);
    }
}
