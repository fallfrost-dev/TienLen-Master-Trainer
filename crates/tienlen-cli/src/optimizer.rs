use tienlen_ai::{AiParams, BotArchetype, NUM_AI_PARAMS, PARAM_BOUNDS};
use tienlen_core::{RuleConfig, Xoshiro256PlusPlus};

use crate::runner::{evaluate_duplicate_4seat, make_train_deal_seeds, AgentSpec, EvalSummary};

#[derive(Clone, Debug)]
pub struct StyleOptimizationResult {
    pub style: BotArchetype,
    pub initial_params: AiParams,
    pub final_params: AiParams,
    pub cem_games: usize,
    pub spsa_games: usize,
}

fn objective_for_style(style: BotArchetype, summary: &EvalSummary) -> f64 {
    match style {
        BotArchetype::TempoAssassin => {
            0.65 * summary.mean_score + 0.35 * ((summary.win_rate - 0.25) * 60.0)
        }
        BotArchetype::ControlTrap => {
            0.85 * summary.mean_score + 0.15 * summary.mean_cut_profit
        }
        BotArchetype::PredatorEV => summary.mean_score,
    }
}

fn league_opponents_for_style(
    style: BotArchetype,
    anchor_iters: u32,
    anchor_dets: u32,
    step: usize,
) -> [AgentSpec; 3] {
    let other_styles: Vec<BotArchetype> = BotArchetype::ALL
        .into_iter()
        .filter(|&s| s != style)
        .collect();
    let heur = AgentSpec::HeuristicDecomp(other_styles[0]);
    let untuned = AgentSpec::UntunedIsmcts { iters: 48 };
    let master_a = AgentSpec::Master {
        style: other_styles[0],
        params: AiParams::for_style(other_styles[0]),
        iters: anchor_iters,
        endgame_dets: anchor_dets,
    };
    let master_b = AgentSpec::Master {
        style: other_styles[1],
        params: AiParams::for_style(other_styles[1]),
        iters: anchor_iters,
        endgame_dets: anchor_dets,
    };

    match step % 3 {
        0 => [master_a, master_b, heur],
        1 => [master_a, untuned, heur],
        _ => [master_b, master_a, AgentSpec::FlatPimc { dets: 6 }],
    }
}

fn next_std_normal(rng: &mut Xoshiro256PlusPlus) -> f64 {
    let u1 = ((rng.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)).max(1e-12);
    let u2 = (rng.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64);
    (-2.0 * u1.ln()).sqrt() * (core::f64::consts::TAU * u2).cos()
}

/// Runs Stage 1 CEM + Stage 2 CRN-SPSA optimization for a single `BotArchetype`.
pub fn optimize_style(
    style: BotArchetype,
    cem_gens: usize,
    cem_pop: usize,
    cem_deals_per_cand: usize,
    spsa_iters: usize,
    spsa_deals_per_eval: usize,
    search_iters: u32,
    endgame_dets: u32,
    num_threads: usize,
    base_seed: u64,
) -> StyleOptimizationResult {
    let initial_params = AiParams::for_style(style);
    let mut rng = Xoshiro256PlusPlus::from_seed(base_seed ^ ((style as u64 + 1) * 0x9E37_79B9_7F4A_7C15));
    let cfg = RuleConfig::default();

    // =========================================================================
    // Stage 1: Cross-Entropy Method (CEM) Warm-Start
    // =========================================================================
    let mut mu = initial_params.to_array();
    let mut sigma = [0.0f32; NUM_AI_PARAMS];
    for i in 0..NUM_AI_PARAMS {
        let span = PARAM_BOUNDS[i].1 - PARAM_BOUNDS[i].0;
        sigma[i] = 0.22 * span;
    }

    let mut cem_games = 0usize;
    let elite_count = ((cem_pop as f32 * 0.25).ceil() as usize).max(2);

    for gen in 0..cem_gens {
        let deals = make_train_deal_seeds(cem_deals_per_cand, (gen * 200) as u64 + (style as u64) * 10000);
        let opps = league_opponents_for_style(style, search_iters, endgame_dets, gen);

        let mut scored: Vec<(f64, AiParams)> = Vec::with_capacity(cem_pop);
        for cand_idx in 0..cem_pop {
            let cand_params = if cand_idx == 0 {
                AiParams::clamp_for_style(mu, style)
            } else {
                let mut raw = [0.0f32; NUM_AI_PARAMS];
                for d in 0..NUM_AI_PARAMS {
                    raw[d] = mu[d] + (sigma[d] as f64 * next_std_normal(&mut rng)) as f32;
                }
                AiParams::clamp_for_style(raw, style)
            };

            let hero = AgentSpec::Master {
                style,
                params: cand_params,
                iters: search_iters,
                endgame_dets,
            };
            let summary = evaluate_duplicate_4seat(hero, opps, &deals, cfg, num_threads);
            cem_games += summary.games;
            scored.push((objective_for_style(style, &summary), cand_params));
        }

        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(core::cmp::Ordering::Equal));
        let mut elite_mean = [0.0f32; NUM_AI_PARAMS];
        for &(_, p) in &scored[..elite_count] {
            let arr = p.to_array();
            for d in 0..NUM_AI_PARAMS {
                elite_mean[d] += arr[d] / elite_count as f32;
            }
        }
        let mut elite_var = [0.0f32; NUM_AI_PARAMS];
        for &(_, p) in &scored[..elite_count] {
            let arr = p.to_array();
            for d in 0..NUM_AI_PARAMS {
                let diff = arr[d] - elite_mean[d];
                elite_var[d] += diff * diff / elite_count as f32;
            }
        }

        for d in 0..NUM_AI_PARAMS {
            let span = PARAM_BOUNDS[d].1 - PARAM_BOUNDS[d].0;
            mu[d] = 0.70 * elite_mean[d] + 0.30 * mu[d];
            let new_sd = elite_var[d].sqrt().max(0.05 * span);
            sigma[d] = 0.70 * new_sd + 0.30 * sigma[d];
        }
        mu = AiParams::clamp_for_style(mu, style).to_array();
        println!(
            "  [CEM {style:?}] gen {}/{cem_gens} | top_obj={:.3} | cem_games={cem_games}",
            gen + 1,
            scored[0].0
        );
    }

    let _cem_params = AiParams::clamp_for_style(mu, style);

    // =========================================================================
    // Stage 2: Common Random Numbers SPSA (CRN-SPSA) Fine-Tuning
    // =========================================================================
    let mut theta = _cem_params.to_array();
    let mut m1 = [0.0f32; NUM_AI_PARAMS];
    let mut m2 = [0.0f32; NUM_AI_PARAMS];
    let mut spsa_games = 0usize;

    for k in 0..spsa_iters {
        let kf = (k + 1) as f32;
        let ak = 0.08 / (kf + 20.0).powf(0.602);
        let ck = 0.09 / kf.powf(0.101);

        let mut delta = [1.0f32; NUM_AI_PARAMS];
        for d in &mut delta {
            if (rng.next_u64() & 1) == 0 {
                *d = -1.0;
            }
        }

        let mut raw_plus = [0.0f32; NUM_AI_PARAMS];
        let mut raw_minus = [0.0f32; NUM_AI_PARAMS];
        for d in 0..NUM_AI_PARAMS {
            let span = PARAM_BOUNDS[d].1 - PARAM_BOUNDS[d].0;
            let step = ck * span * delta[d];
            raw_plus[d] = theta[d] + step;
            raw_minus[d] = theta[d] - step;
        }
        let p_plus = AiParams::clamp_for_style(raw_plus, style);
        let p_minus = AiParams::clamp_for_style(raw_minus, style);

        // CRN: identical deal seeds and identical opponent lineup for theta+ and theta-!
        let deals = make_train_deal_seeds(
            spsa_deals_per_eval,
            50_000 + (k * 100) as u64 + (style as u64) * 30000,
        );
        let opps = league_opponents_for_style(style, search_iters, endgame_dets, k);

        let s_plus = evaluate_duplicate_4seat(
            AgentSpec::Master {
                style,
                params: p_plus,
                iters: search_iters,
                endgame_dets,
            },
            opps,
            &deals,
            cfg,
            num_threads,
        );
        let s_minus = evaluate_duplicate_4seat(
            AgentSpec::Master {
                style,
                params: p_minus,
                iters: search_iters,
                endgame_dets,
            },
            opps,
            &deals,
            cfg,
            num_threads,
        );
        spsa_games += s_plus.games + s_minus.games;

        let y_plus = objective_for_style(style, &s_plus);
        let y_minus = objective_for_style(style, &s_minus);
        let diff = (y_plus - y_minus) as f32 / 25.0; // normalize ~25 chip scale

        for d in 0..NUM_AI_PARAMS {
            let span = PARAM_BOUNDS[d].1 - PARAM_BOUNDS[d].0;
            if span <= 1e-6 {
                continue;
            }
            let g = diff / (2.0 * ck * delta[d]);
            m1[d] = 0.85 * m1[d] + 0.15 * g;
            m2[d] = 0.99 * m2[d] + 0.01 * g * g;
            let update = ak * span * (m1[d] / (m2[d].sqrt() + 1e-4)).clamp(-2.5, 2.5);
            theta[d] += update;
        }
        theta = AiParams::clamp_for_style(theta, style).to_array();

        if (k + 1) % 25 == 0 || k + 1 == spsa_iters {
            println!(
                "  [SPSA {style:?}] iter {}/{spsa_iters} | y+={y_plus:.2} y-={y_minus:.2} | spsa_games={spsa_games}",
                k + 1
            );
        }
    }

    let final_params = AiParams::clamp_for_style(theta, style);

    StyleOptimizationResult {
        style,
        initial_params,
        final_params,
        cem_games,
        spsa_games,
    }
}
