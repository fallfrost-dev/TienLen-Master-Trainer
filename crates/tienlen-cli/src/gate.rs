use super::*;
use tienlen_core::Action;
pub fn run(threads: usize) {
    let full = std::env::args().any(|s| s == "--master");
    let deals = make_heldout_deal_seeds(500, 10_000);
    let heuristic = BotArchetype::ALL.map(AgentSpec::HeuristicDecomp);
    for style in [
        BotArchetype::PredatorEV,
        BotArchetype::TempoAssassin,
        BotArchetype::ControlTrap,
    ] {
        let hero = AgentSpec::Master {
            style,
            params: AiParams::for_style(style),
            iters: if full { 900 } else { 160 },
            endgame_dets: if full { 24 } else { 10 },
        };
        for (name, opps) in [
            ("greedy", [AgentSpec::GreedyLowest; 3]),
            ("heuristic", heuristic),
        ] {
            if style != BotArchetype::PredatorEV && name == "greedy" {
                continue;
            }
            let s = evaluate_duplicate_4seat(hero, opps, &deals, RuleConfig::default(), threads);
            println!(
                "{style:?} {name} n={} win={:.4} cong={:.4} score={:.3}",
                s.games, s.win_rate, s.cong_rate, s.mean_score
            );
        }
    }
}
pub fn divergence() {
    let mut n = 0;
    let mut same = 0;
    let mut wins = 0;
    let mut correct = 0;
    let mut bots = BotArchetype::ALL.map(|s| MasterAi::new(AiConfig::master(s, 0xA1_2026)));
    for seed in 500000..501000 {
        let mut game = GameState::new(seed, RuleConfig::default(), true, None);
        let mut greedy = tienlen_ai::GreedyLowestBot;
        while !game.is_terminal() {
            let v = game.ai_view(game.current_turn());
            let finishes = |a: &Action| matches!(a,Action::Play(c) if c.mask==v.my_hand);
            if v.legal_actions.len() > 1 {
                if wins < 100 && v.legal_actions.iter().filter(|a| finishes(a)).count() == 1 {
                    wins += 1;
                    for ai in &mut bots {
                        correct += usize::from(finishes(&ai.choose_action(&v)));
                    }
                } else if n < 100 && v.public.hand_counts.iter().any(|c| (1..=5).contains(c)) {
                    let (a, s) = bots[2].choose_action_with_stats(&v);
                    let mut ev: Vec<_> = s
                        .root_top_moves
                        .iter()
                        .filter(|m| m.visits >= 5)
                        .map(|m| m.mean_value * 60.)
                        .collect();
                    ev.sort_by(|a, b| b.total_cmp(a));
                    if s.solver_used == tienlen_ai::SolverKind::Ismcts
                        && ev.len() > 1
                        && ev[0] - ev[1] < 0.6
                    {
                        n += 1;
                        let b = bots[0].choose_action(&v);
                        let c = bots[1].choose_action(&v);
                        same += usize::from(a == b && a == c);
                    }
                }
            }
            if wins == 100 && n == 100 {
                break;
            }
            game.step(greedy.choose_action(&v)).unwrap();
        }
        if wins == 100 && n == 100 {
            break;
        }
    }
    println!(
        "agreement={same}/{n}, immediate wins={correct}/{}",
        3 * wins
    );
}
