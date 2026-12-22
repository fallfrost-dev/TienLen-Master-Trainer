use std::sync::atomic::{AtomicUsize, Ordering};
use tienlen_ai::{AiConfig, BotArchetype as Style, HeuristicDecompBot, MasterAi};
use tienlen_core::{thoi_penalty, AiAgent, GameMode, GameState, PlayerId, RuleConfig};

fn old(seed: u64, it: u32) -> Box<dyn AiAgent> {
    let mut cfg = control_ai::AiConfig::master(control_ai::BotArchetype::PredatorEV, seed);
    cfg.iterations = it;
    if it == 160 {
        cfg.endgame_determinizations = 10;
    }
    Box::new(control_ai::MasterAi::new(cfg))
}
fn game(index: usize, mask: u8, mode: &str, it: u32) -> [f64; 6] {
    let seat = index % 4;
    let seed = (110009 + 10 * (index / 4)) as u64;
    let mut cfg = RuleConfig::default();
    if mode == "rank" {
        cfg.game_mode = GameMode::NhatNhiBaBet;
    }
    let mut game = GameState::new(seed, cfg, false, Some(PlayerId(((seed >> 2) & 3) as u8)));
    let instant = game.is_terminal();
    let mut agents: [Box<dyn AiAgent>; 4] = std::array::from_fn(|s| -> Box<dyn AiAgent> {
        let rng = seed ^ ((s as u64 + 1) * 0x101);
        if s == seat {
            if mask == 8 {
                return old(rng, it);
            }
            let mut cfg = AiConfig::master(Style::PredatorEV, rng);
            cfg.iterations = it;
            if it == 160 {
                cfg.endgame_determinizations = 10;
            }
            if std::env::args().nth(5).as_deref() == Some("round1") {
                cfg.params.win_vs_ev_lambda = 0.;
            }
            let mut bot = MasterAi::new(cfg);
            bot.modules = mask;
            Box::new(bot)
        } else if mode == "duel" {
            old(rng, it)
        } else {
            Box::new(HeuristicDecompBot::new(Style::ALL[(s + 3 - seat) % 4]))
        }
    });
    while !game.is_terminal() {
        let s = game.current_turn();
        let a = agents[s.index()].choose_action(&game.ai_view(s));
        game.step(a).unwrap();
    }
    let p = game.public();
    let win = p.finished_order.first().is_some_and(|s| s.index() == seat);
    let rank = p
        .finished_order
        .iter()
        .position(|s| s.index() == seat)
        .unwrap_or(3)
        + 1;
    let hand = game.reveal_hands_if_terminal().unwrap()[seat];
    let score = game.round_scores().unwrap();
    [
        win as u8 as f64,
        score[seat] as f64,
        if p.finished_order.len() >= 3 {
            rank as f64
        } else {
            0.
        },
        (!instant && hand.len() == 13 && !win) as u8 as f64,
        (!instant && thoi_penalty(hand, &cfg.penalties) > 0) as u8 as f64,
        (score.iter().sum::<i32>() - score[seat]) as f64 / 3.,
    ]
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let n: usize = args[2].parse().unwrap();
    assert!(n >= 8 && n % 4 == 0);
    assert!(matches!(args[1].as_str(), "rank" | "duel" | "heuristic"));
    let mut control = None;
    let it = args[3].parse().unwrap();
    for mask in args[4].split(',').map(|m| m.parse::<u8>().unwrap()) {
        assert!(mask <= 8);
        let cursor = AtomicUsize::new(0);
        let mode = &args[1];
        let mut rows = std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..std::thread::available_parallelism().unwrap().get())
                .map(|_| {
                    scope.spawn(|| {
                        let mut rows = vec![];
                        loop {
                            let i = cursor.fetch_add(1, Ordering::Relaxed);
                            if i >= n {
                                break;
                            }
                            rows.push((i, game(i, mask, mode, it)));
                        }
                        rows
                    })
                })
                .collect();
            jobs.into_iter()
                .flat_map(|j| j.join().unwrap())
                .collect::<Vec<_>>()
        });
        rows.sort_by_key(|r| r.0);
        let avg = |j: usize| rows.iter().map(|r| r.1[j]).sum::<f64>() / n as f64;
        let rank_n = rows.iter().filter(|r| r.1[2] > 0.).count();
        let rank = if rank_n == 0 {
            "N/A".to_string()
        } else {
            format!("{:.3}", avg(2) * n as f64 / rank_n as f64)
        };
        let deals: Vec<f64> = rows
            .chunks_exact(4)
            .map(|d| d.iter().map(|r| r.1[1]).sum::<f64>() / 4.)
            .collect();
        if mask == 8 {
            control = Some(deals);
        } else if let Some(base) = &control {
            let m = deals.len() as f64;
            let delta = deals.iter().zip(base).map(|(x, y)| x - y).sum::<f64>() / m;
            let se = (deals
                .iter()
                .zip(base)
                .map(|(x, y)| (x - y - delta).powi(2))
                .sum::<f64>()
                / (m * (m - 1.)))
                .sqrt();
            println!(
                "vs control EV={delta:.4} CI95=[{:.3},{:.3}]",
                delta - 1.96 * se,
                delta + 1.96 * se
            );
        }
        let diff = avg(1) - avg(5);
        let var = rows
            .chunks_exact(4)
            .map(|d| (d.iter().map(|r| r.1[1] - r.1[5]).sum::<f64>() / 4. - diff).powi(2))
            .sum::<f64>();
        let se = (var / ((n / 4) * (n / 4 - 1)) as f64).sqrt();
        println!("{mode} {mask} n={n} it={it} win={:.2} EV={:.4} rank={rank} ranked={rank_n} cong={:.2} stale={:.2} oppEV={:.4} diff95=[{:.3},{:.3}]",100.*avg(0),avg(1),100.*avg(3),100.*avg(4),avg(5),diff-1.96*se,diff+1.96*se);
    }
}
