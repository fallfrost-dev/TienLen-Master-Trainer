use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use tienlen_ai::{
    AiConfig, AiParams, BotArchetype, FlatPimcBot, GreedyLowestBot, HeuristicDecompBot, MasterAi,
    RandomBot, UntunedIsmctsBot,
};
use tienlen_core::{AiAgent, GameMode, GameState, PlayerId, PublicEvent, RuleConfig, TWOS_MASK};

/// Per-game behavioral & EV stats collected for a target seat.
#[derive(Clone, Copy, Debug, Default)]
pub struct SeatGameMetrics {
    pub score: i32,
    pub won: bool,
    pub cut_net_profit: i32,
    pub cong_count: u8,
    pub free_leads: u32,
    pub total_lead_cards: u32,
    pub twos_played: u32,
    pub sum_two_play_turn: u32,
}

/// Aggregated statistics across N games (or N/4 4-seat rotated deals).
#[derive(Clone, Debug, Default)]
pub struct EvalSummary {
    pub games: usize,
    pub mean_score: f64,
    pub ci95_low: f64,
    pub ci95_high: f64,
    pub win_rate: f64,
    pub mean_cut_profit: f64,
    pub cong_rate: f64,
    pub mean_lead_len: f64,
    pub mean_two_play_turn: f64,
    pub per_seat_mean_score: [f64; 4],
    pub per_deal_rotated_ev: Vec<f64>,
    pub elapsed_ms: u128,
}

#[derive(Clone, Copy, Debug)]
pub enum AgentSpec {
    Master {
        style: BotArchetype,
        params: AiParams,
        iters: u32,
        endgame_dets: u32,
    },
    UntunedIsmcts {
        iters: u32,
    },
    FlatPimc {
        dets: u32,
    },
    HeuristicDecomp(BotArchetype),
    GreedyLowest,
    Random,
}

impl AgentSpec {
    pub fn build(&self, seed: u64) -> Box<dyn AiAgent> {
        match *self {
            Self::Master {
                style,
                params,
                iters,
                endgame_dets,
            } => Box::new(MasterAi::new(AiConfig {
                style,
                params,
                iterations: iters,
                endgame_determinizations: endgame_dets,
                seed,
                use_endgame_solver: true,
                use_belief_inference: true,
                endgame_card_threshold: 14,
            })),
            Self::UntunedIsmcts { iters } => Box::new(UntunedIsmctsBot::new(iters, seed)),
            Self::FlatPimc { dets } => Box::new(FlatPimcBot::new(dets, seed)),
            Self::HeuristicDecomp(style) => Box::new(HeuristicDecompBot::new(style)),
            Self::GreedyLowest => Box::new(GreedyLowestBot),
            Self::Random => Box::new(RandomBot::new(seed)),
        }
    }
}

/// Plays a single 4-player game with exact seat assignments, returning metrics for `target_seat`.
pub fn play_single_game(
    deal_seed: u64,
    config: RuleConfig,
    is_first_game: bool,
    prev_winner: Option<PlayerId>,
    specs: &[AgentSpec; 4],
    target_seat: usize,
) -> SeatGameMetrics {
    let mut gs = GameState::new(deal_seed, config, is_first_game, prev_winner);
    let mut agents = [
        specs[0].build(deal_seed ^ 0x101),
        specs[1].build(deal_seed ^ 0x202),
        specs[2].build(deal_seed ^ 0x303),
        specs[3].build(deal_seed ^ 0x404),
    ];

    let mut free_leads = 0u32;
    let mut total_lead_cards = 0u32;
    let mut twos_played = 0u32;
    let mut sum_two_play_turn = 0u32;
    let mut turn_idx = 0u32;

    while !gs.is_terminal() {
        let turn = gs.current_turn();
        let view = gs.ai_view(turn);
        let was_free_lead = view.public.current_trick.is_none();
        let act = agents[turn.index()].choose_action(&view);

        if turn.index() == target_seat {
            if let tienlen_core::Action::Play(c) = act {
                if was_free_lead {
                    free_leads += 1;
                    total_lead_cards += c.len() as u32;
                }
                if (c.mask.0 & TWOS_MASK) != 0 {
                    twos_played += 1;
                    sum_two_play_turn += turn_idx;
                }
            }
        }
        turn_idx += 1;
        gs.step(act).expect("agent produced illegal action");
    }

    let scores = gs.round_scores().unwrap();
    let pub_state = gs.public();
    let won = pub_state
        .finished_order
        .first()
        .is_some_and(|&w| w.index() == target_seat);

    let mut cut_net_profit = 0i32;
    for ev in &pub_state.event_history {
        if let PublicEvent::CutSettled {
            victim,
            cutter,
            amount,
        } = *ev
        {
            if cutter.index() == target_seat {
                cut_net_profit += amount;
            } else if victim.index() == target_seat {
                cut_net_profit -= amount;
            }
        }
    }

    let cong_count = if pub_state.hand_counts[target_seat] == 13 && !won {
        1
    } else {
        0
    };

    SeatGameMetrics {
        score: scores[target_seat],
        won,
        cut_net_profit,
        cong_count,
        free_leads,
        total_lead_cards,
        twos_played,
        sum_two_play_turn,
    }
}

/// Evaluates `hero` against a fixed 3-opponent lineup across `num_deals` deals x 4 seat rotations
/// (`4 * num_deals` total games) using lock-free work-stealing across `num_threads`.
pub fn evaluate_duplicate_4seat(
    hero: AgentSpec,
    opps: [AgentSpec; 3],
    deal_seeds: &[u64],
    rule_config: RuleConfig,
    num_threads: usize,
) -> EvalSummary {
    let t0 = Instant::now();
    let n_deals = deal_seeds.len();
    let results = Mutex::new(vec![[SeatGameMetrics::default(); 4]; n_deals]);
    let cursor = AtomicUsize::new(0);
    let threads = num_threads.max(1).min(n_deals.max(1));

    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut local = Vec::with_capacity(16);
                loop {
                    let start = cursor.fetch_add(4, Ordering::Relaxed);
                    if start >= n_deals {
                        break;
                    }
                    let end = (start + 4).min(n_deals);
                    for i in start..end {
                        let seed = deal_seeds[i];
                        let is_first = seed % 2 == 0;
                        let mut row = [SeatGameMetrics::default(); 4];
                        for rot in 0..4usize {
                            let mut lineup = [opps[0], opps[1], opps[2], opps[0]];
                            lineup[rot] = hero;
                            lineup[(rot + 1) & 3] = opps[0];
                            lineup[(rot + 2) & 3] = opps[1];
                            lineup[(rot + 3) & 3] = opps[2];
                            let prev_w = if is_first {
                                None
                            } else {
                                Some(PlayerId(((seed >> 2) & 3) as u8))
                            };
                            row[rot] =
                                play_single_game(seed, rule_config, is_first, prev_w, &lineup, rot);
                        }
                        local.push((i, row));
                    }
                }
                let mut guard = results.lock().unwrap();
                for (i, row) in local {
                    guard[i] = row;
                }
            });
        }
    });

    let final_results = results.into_inner().unwrap();
    summarize_rotated_results(&final_results, t0.elapsed().as_millis())
}

pub fn summarize_rotated_results(
    deal_metrics: &[[SeatGameMetrics; 4]],
    elapsed_ms: u128,
) -> EvalSummary {
    let n_deals = deal_metrics.len();
    let games = n_deals * 4;
    if games == 0 {
        return EvalSummary::default();
    }

    let mut per_deal_ev = Vec::with_capacity(n_deals);
    let mut seat_sum = [0i64; 4];
    let mut wins = 0usize;
    let mut cut_sum = 0i64;
    let mut cong_sum = 0usize;
    let mut lead_cards = 0u64;
    let mut free_leads = 0u64;
    let mut two_turns = 0u64;
    let mut twos = 0u64;

    for row in deal_metrics {
        let mut deal_s = 0i64;
        for (seat, m) in row.iter().enumerate() {
            deal_s += m.score as i64;
            seat_sum[seat] += m.score as i64;
            if m.won {
                wins += 1;
            }
            cut_sum += m.cut_net_profit as i64;
            cong_sum += m.cong_count as usize;
            lead_cards += m.total_lead_cards as u64;
            free_leads += m.free_leads as u64;
            two_turns += m.sum_two_play_turn as u64;
            twos += m.twos_played as u64;
        }
        per_deal_ev.push(deal_s as f64 / 4.0);
    }

    let mean_score = per_deal_ev.iter().sum::<f64>() / n_deals as f64;
    let (ci95_low, ci95_high) = bootstrap_ci95(&per_deal_ev, 0xB007_574A);

    let mut per_seat_mean_score = [0.0f64; 4];
    for s in 0..4 {
        per_seat_mean_score[s] = seat_sum[s] as f64 / n_deals as f64;
    }

    EvalSummary {
        games,
        mean_score,
        ci95_low,
        ci95_high,
        win_rate: wins as f64 / games as f64,
        mean_cut_profit: cut_sum as f64 / games as f64,
        cong_rate: cong_sum as f64 / games as f64,
        mean_lead_len: if free_leads > 0 {
            lead_cards as f64 / free_leads as f64
        } else {
            0.0
        },
        mean_two_play_turn: if twos > 0 {
            two_turns as f64 / twos as f64
        } else {
            0.0
        },
        per_seat_mean_score,
        per_deal_rotated_ev: per_deal_ev,
        elapsed_ms,
    }
}

/// Computes paired bootstrap 95% CI `(lo, hi)` over per-deal differences `a[i] - b[i]`.
pub fn paired_bootstrap_ci95(a: &[f64], b: &[f64], seed: u64) -> (f64, f64, f64) {
    let n = a.len().min(b.len());
    if n == 0 {
        return (0.0, 0.0, 0.0);
    }
    let diffs: Vec<f64> = (0..n).map(|i| a[i] - b[i]).collect();
    let mean = diffs.iter().sum::<f64>() / n as f64;
    let (lo, hi) = bootstrap_ci95(&diffs, seed);
    (mean, lo, hi)
}

fn bootstrap_ci95(samples: &[f64], seed: u64) -> (f64, f64) {
    let n = samples.len();
    if n <= 1 {
        let v = samples.first().copied().unwrap_or(0.0);
        return (v, v);
    }
    let mut rng = tienlen_core::Xoshiro256PlusPlus::from_seed(seed);
    let reps = 2000usize;
    let mut means = Vec::with_capacity(reps);
    for _ in 0..reps {
        let mut s = 0.0f64;
        for _ in 0..n {
            let idx = rng.gen_range_usize(n);
            s += samples[idx];
        }
        means.push(s / n as f64);
    }
    means.sort_by(|x, y| x.partial_cmp(y).unwrap_or(core::cmp::Ordering::Equal));
    let lo = means[(reps as f64 * 0.025) as usize];
    let hi = means[((reps as f64 * 0.975) as usize).min(reps - 1)];
    (lo, hi)
}

/// Generates disjoint train vs held-out deal seeds (`seed % 10 != 9` vs `seed % 10 == 9`).
pub fn make_train_deal_seeds(count: usize, offset: u64) -> Vec<u64> {
    let mut out = Vec::with_capacity(count);
    let mut x = offset;
    while out.len() < count {
        if x % 10 != 9 {
            out.push(100_000 + x);
        }
        x += 1;
    }
    out
}

pub fn make_heldout_deal_seeds(count: usize, offset: u64) -> Vec<u64> {
    let mut out = Vec::with_capacity(count);
    let mut x = offset;
    while out.len() < count {
        if x % 10 == 9 {
            out.push(100_000 + x);
        }
        x += 1;
    }
    out
}

#[allow(dead_code)]
fn _keep_game_mode(_m: GameMode) {}
