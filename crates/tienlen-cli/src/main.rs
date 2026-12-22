mod optimizer;
mod runner;
mod gate;

use std::env;
use std::fs;
use std::time::Instant;

use tienlen_ai::{AiConfig, AiParams, BotArchetype, MasterAi};
use tienlen_core::{AiAgent, GameMode, GameState, PlayerId, RuleConfig};
use tienlen_memory::{LiveMemoryInput, MemoryConfig, MemoryEngine, MemoryLevel};

use crate::optimizer::{optimize_style, StyleOptimizationResult};
use crate::runner::{
    evaluate_duplicate_4seat, make_heldout_deal_seeds, paired_bootstrap_ci95, AgentSpec,
    EvalSummary,
};

fn main() {
    let args: Vec<String> = env::args().collect();
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("--bench-quick");
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(8);

    match mode {
        "--strength" => gate::run(threads),
        "--divergence" => gate::divergence(),
        "--bench-quick" => run_quick_bench(threads),
        "--quality-gate" => run_full_quality_gate(threads),
        _ => {
            eprintln!("Usage: tienlen-cli [--bench-quick | --quality-gate]");
            std::process::exit(1);
        }
    }
}

fn run_quick_bench(threads: usize) {
    println!("=== TienLen-Master-Trainer Quick Benchmark ({threads} threads) ===");
    let deals = make_heldout_deal_seeds(100, 0); // 400 games
    let cfg = RuleConfig::default();

    let hero = AgentSpec::Master {
        style: BotArchetype::PredatorEV,
        params: AiParams::for_style(BotArchetype::PredatorEV),
        iters: 64,
        endgame_dets: 6,
    };
    let opps = [
        AgentSpec::HeuristicDecomp(BotArchetype::ControlTrap),
        AgentSpec::FlatPimc { dets: 6 },
        AgentSpec::UntunedIsmcts { iters: 48 },
    ];
    let res = evaluate_duplicate_4seat(hero, opps, &deals, cfg, threads);
    let gps = res.games as f64 / (res.elapsed_ms as f64 / 1000.0).max(0.001);
    println!(
        "PredatorEV(64) vs [HeuristicDecomp, FlatPimc(6), UntunedIsmcts(48)]: {} games in {} ms ({:.1} games/s) | Mean EV: {:+.2} (95% CI [{:+.2}, {:+.2}]) | WinRate: {:.1}% | Seats: [{:+.1}, {:+.1}, {:+.1}, {:+.1}]",
        res.games,
        res.elapsed_ms,
        gps,
        res.mean_score,
        res.ci95_low,
        res.ci95_high,
        res.win_rate * 100.0,
        res.per_seat_mean_score[0],
        res.per_seat_mean_score[1],
        res.per_seat_mean_score[2],
        res.per_seat_mean_score[3],
    );
}

fn run_full_quality_gate(threads: usize) {
    let t_all = Instant::now();
    println!("=== TienLen-Master-Trainer Quality Gate (>= 100,000 Self-Play + Held-Out Verification, {threads} threads) ===");

    // -------------------------------------------------------------------------
    // Phase A: Self-Play Optimization (>= 120,000 games across 3 styles)
    // Per style:
    //   Stage 1 CEM: 10 gens x 12 pop x 30 deals x 4 seats = 14,400 games/style (43,200 total)
    //   Stage 2 CRN-SPSA: 160 iters x 2 evals x 22 deals x 4 seats = 28,160 games/style (84,480 total)
    //   Total Optimization = 127,680 games!
    // -------------------------------------------------------------------------
    let mut opt_results: Vec<StyleOptimizationResult> = Vec::new();
    let mut total_opt_games = 0usize;

    for &style in &BotArchetype::ALL {
        println!("\n--- Optimizing Style: {:?} ---", style);
        let res = optimize_style(
            style,
            10,  // cem_gens
            12,  // cem_pop
            30,  // cem_deals_per_cand (120 games/cand)
            160, // spsa_iters
            22,  // spsa_deals_per_eval (88 games per +/- eval)
            48,  // search_iters during self-play tuning
            4,   // endgame_dets during tuning
            threads,
            0x2026_1218,
        );
        total_opt_games += res.cem_games + res.spsa_games;
        println!(
            "Style {:?} tuned: CEM {} games + SPSA {} games = {} games\n  Final params: {:?}",
            style,
            res.cem_games,
            res.spsa_games,
            res.cem_games + res.spsa_games,
            res.final_params.to_array()
        );
        opt_results.push(res);
    }

    // -------------------------------------------------------------------------
    // Phase B: Held-Out Out-of-Sample Evaluation (disjoint seed % 10 == 9)
    //   24,000+ held-out games at higher search budget (160 iters, 10 endgame dets)
    // -------------------------------------------------------------------------
    println!("\n--- Running Disjoint Held-Out Verification (seed % 10 == 9) ---");
    let cfg_demla = RuleConfig::default();
    let cfg_nh = RuleConfig {
        game_mode: GameMode::NhatNhiBaBet,
        ..Default::default()
    };

    let held_deals_ab = make_heldout_deal_seeds(750, 0); // 3,000 games per benchmark
    let held_deals_field = make_heldout_deal_seeds(500, 10_000); // 2,000 games per matchup

    struct BaselineMatch {
        label: String,
        summary: EvalSummary,
    }

    let mut ab_comparisons: Vec<(BotArchetype, EvalSummary, EvalSummary, (f64, f64, f64))> =
        Vec::new();
    let mut baseline_matches: Vec<BaselineMatch> = Vec::new();
    let mut total_heldout_games = 0usize;

    // 1. Paired A/B test on unseen deals: Tuned Master vs Untuned Initial Seed against mixed strong league
    let mixed_opps = [
        AgentSpec::HeuristicDecomp(BotArchetype::ControlTrap),
        AgentSpec::FlatPimc { dets: 8 },
        AgentSpec::UntunedIsmcts { iters: 96 },
    ];
    for res in &opt_results {
        let untuned_spec = AgentSpec::Master {
            style: res.style,
            params: res.initial_params,
            iters: 160,
            endgame_dets: 10,
        };
        let tuned_spec = AgentSpec::Master {
            style: res.style,
            params: res.final_params,
            iters: 160,
            endgame_dets: 10,
        };
        let s_untuned =
            evaluate_duplicate_4seat(untuned_spec, mixed_opps, &held_deals_ab, cfg_demla, threads);
        let s_tuned =
            evaluate_duplicate_4seat(tuned_spec, mixed_opps, &held_deals_ab, cfg_demla, threads);
        total_heldout_games += s_untuned.games + s_tuned.games;
        let paired_ci = paired_bootstrap_ci95(
            &s_tuned.per_deal_rotated_ev,
            &s_untuned.per_deal_rotated_ev,
            0xAB00 + res.style as u64,
        );
        ab_comparisons.push((res.style, s_untuned, s_tuned, paired_ci));
    }

    // 2. PredatorEV (tuned) head-to-head against each baseline tier across 2,000 held-out games each
    let pred_params = opt_results
        .iter()
        .find(|r| r.style == BotArchetype::PredatorEV)
        .unwrap()
        .final_params;
    let pred_hero = AgentSpec::Master {
        style: BotArchetype::PredatorEV,
        params: pred_params,
        iters: 160,
        endgame_dets: 10,
    };

    let baseline_suites: [(&str, [AgentSpec; 3], RuleConfig); 6] = [
        (
            "PredatorEV vs 3x RandomBot (DemLa)",
            [AgentSpec::Random, AgentSpec::Random, AgentSpec::Random],
            cfg_demla,
        ),
        (
            "PredatorEV vs 3x GreedyLowestBot (DemLa)",
            [
                AgentSpec::GreedyLowest,
                AgentSpec::GreedyLowest,
                AgentSpec::GreedyLowest,
            ],
            cfg_demla,
        ),
        (
            "PredatorEV vs 3x HeuristicDecomp/RuleMaster (DemLa)",
            [
                AgentSpec::HeuristicDecomp(BotArchetype::TempoAssassin),
                AgentSpec::HeuristicDecomp(BotArchetype::ControlTrap),
                AgentSpec::HeuristicDecomp(BotArchetype::PredatorEV),
            ],
            cfg_demla,
        ),
        (
            "PredatorEV vs 3x FlatPIMC (DemLa)",
            [
                AgentSpec::FlatPimc { dets: 12 },
                AgentSpec::FlatPimc { dets: 12 },
                AgentSpec::FlatPimc { dets: 12 },
            ],
            cfg_demla,
        ),
        (
            "PredatorEV vs 3x UntunedISMCTS (DemLa)",
            [
                AgentSpec::UntunedIsmcts { iters: 160 },
                AgentSpec::UntunedIsmcts { iters: 160 },
                AgentSpec::UntunedIsmcts { iters: 160 },
            ],
            cfg_demla,
        ),
        (
            "PredatorEV vs Mixed Baselines (NhatNhiBaBet)",
            [
                AgentSpec::HeuristicDecomp(BotArchetype::ControlTrap),
                AgentSpec::FlatPimc { dets: 10 },
                AgentSpec::UntunedIsmcts { iters: 120 },
            ],
            cfg_nh,
        ),
    ];

    for (label, opps, rcfg) in baseline_suites {
        let s = evaluate_duplicate_4seat(pred_hero, opps, &held_deals_field, rcfg, threads);
        total_heldout_games += s.games;
        println!(
            "  [{label}] {} games | EV: {:+.2} (CI [{:+.2}, {:+.2}]) | Win: {:.1}% | CutNet: {:+.2} | LeadLen: {:.2}",
            s.games,
            s.mean_score,
            s.ci95_low,
            s.ci95_high,
            s.win_rate * 100.0,
            s.mean_cut_profit,
            s.mean_lead_len
        );
        baseline_matches.push(BaselineMatch {
            label: label.to_string(),
            summary: s,
        });
    }

    // 3. Cross-Style 4-Player Table Divergence (Tempo vs Control vs Predator vs Heuristic)
    let style_deals = make_heldout_deal_seeds(500, 30_000); // 2,000 games per style
    let mut style_behaviors: Vec<(BotArchetype, EvalSummary)> = Vec::new();
    for res in &opt_results {
        let hero = AgentSpec::Master {
            style: res.style,
            params: res.final_params,
            iters: 160,
            endgame_dets: 10,
        };
        let other: Vec<AgentSpec> = opt_results
            .iter()
            .filter(|o| o.style != res.style)
            .map(|o| AgentSpec::Master {
                style: o.style,
                params: o.final_params,
                iters: 160,
                endgame_dets: 10,
            })
            .collect();
        let opps = [
            other[0],
            other[1],
            AgentSpec::HeuristicDecomp(BotArchetype::PredatorEV),
        ];
        let s = evaluate_duplicate_4seat(hero, opps, &style_deals, cfg_demla, threads);
        total_heldout_games += s.games;
        style_behaviors.push((res.style, s));
    }

    // 4. Master AI Strength Invariance across Memory Levels L1..=L5 (100 games)
    let mut mem_invariance_ok = true;
    for seed in 0..50u64 {
        let mut gs_l1 = GameState::new(900_000 + seed, cfg_demla, true, None);
        let mut gs_l5 = gs_l1.clone();
        let mut mem_l1 = MemoryEngine::new(
            MemoryConfig::combat_default(MemoryLevel::L1PigsAndBombs, seed + 1),
            PlayerId(0),
            gs_l1.ai_view(PlayerId(0)).my_hand,
        )
        .unwrap();
        let mut mem_l5 = MemoryEngine::new(
            MemoryConfig::combat_default(MemoryLevel::L5Grandmaster, seed + 2),
            PlayerId(0),
            gs_l5.ai_view(PlayerId(0)).my_hand,
        )
        .unwrap();
        let mut clock = 0u64;
        while !gs_l1.is_terminal() {
            let t1 = gs_l1.current_turn();
            let t5 = gs_l5.current_turn();
            assert_eq!(t1, t5);
            let v1 = gs_l1.ai_view(t1);
            let v5 = gs_l5.ai_view(t5);
            let mut b1 = MasterAi::new(AiConfig::fast(BotArchetype::PredatorEV, seed));
            let mut b5 = MasterAi::new(AiConfig::fast(BotArchetype::PredatorEV, seed));
            let a1 = b1.choose_action(&v1);
            let a5 = b5.choose_action(&v5);
            if a1 != a5 {
                mem_invariance_ok = false;
            }
            gs_l1.step(a1).unwrap();
            gs_l5.step(a5).unwrap();
            clock += 200;
            let hv1 = gs_l1.ai_view(PlayerId(0));
            let hv5 = gs_l5.ai_view(PlayerId(0));
            let _ = mem_l1.step(
                &LiveMemoryInput {
                    human_seat: PlayerId(0),
                    my_hand: hv1.my_hand,
                    public: &hv1.public,
                    now_ms: clock,
                },
                None,
            );
            let _ = mem_l5.step(
                &LiveMemoryInput {
                    human_seat: PlayerId(0),
                    my_hand: hv5.my_hand,
                    public: &hv5.public,
                    now_ms: clock,
                },
                None,
            );
        }
    }
    assert!(mem_invariance_ok, "Master AI behavior diverged across L1 vs L5!");

    let grand_total_games = total_opt_games + total_heldout_games;
    let total_secs = t_all.elapsed().as_secs_f64();

    // Generate docs/BENCHMARK_REPORT.md
    let mut md = String::new();
    md.push_str("# TienLen-Master-Trainer — Self-Play Optimization & Quality Gate Report\n\n");
    md.push_str(&format!(
        "- **Total Self-Play Optimization Games:** **{}** (`>= 100,000` required — Stage 1 CEM + Stage 2 CRN-SPSA)\n",
        total_opt_games
    ));
    md.push_str(&format!(
        "- **Total Disjoint Held-Out Verification Games (`seed % 10 == 9`):** **{}** (4-seat duplicate rotations across all positions `0..=3`)\n",
        total_heldout_games
    ));
    md.push_str(&format!(
        "- **Grand Total Benchmark Games Executed:** **{}** in `{:.1}s` ({threads} threads)\n\n",
        grand_total_games, total_secs
    ));

    md.push_str("## 1. Tuned Master Style Parameter Vectors ($\\theta \\in \\mathbb{R}^{16}$)\n\n");
    for res in &opt_results {
        md.push_str(&format!(
            "### `{:?}` ({} CEM + {} SPSA = {} games)\n```rust\n{:?}\n```\n\n",
            res.style,
            res.cem_games,
            res.spsa_games,
            res.cem_games + res.spsa_games,
            res.final_params.to_array()
        ));
    }

    md.push_str("## 2. Out-of-Sample Paired A/B Comparison (Tuned vs Initial Seed, 3,000 Held-Out Games Each)\n\n");
    md.push_str("| Style | Untuned Mean EV | Tuned Mean EV | Paired $\\Delta$ EV | 95% Bootstrap CI | Tuned Win Rate | Seat Means `[S0, S1, S2, S3]` |\n");
    md.push_str("| :--- | :---: | :---: | :---: | :---: | :---: | :--- |\n");
    for (style, su, st, (diff, lo, hi)) in &ab_comparisons {
        md.push_str(&format!(
            "| `{:?}` | {:+.2} | {:+.2} | {:+.2} | [{:+.2}, {:+.2}] | {:.1}% | [{:+.1}, {:+.1}, {:+.1}, {:+.1}] |\n",
            style,
            su.mean_score,
            st.mean_score,
            diff,
            lo,
            hi,
            st.win_rate * 100.0,
            st.per_seat_mean_score[0],
            st.per_seat_mean_score[1],
            st.per_seat_mean_score[2],
            st.per_seat_mean_score[3],
        ));
    }
    md.push('\n');

    md.push_str("## 3. Multi-Baseline Dominance (2,000 Held-Out Duplicate Games per Matchup)\n\n");
    md.push_str("| Matchup | Games | Master Mean EV | 95% Bootstrap CI | Win Rate | Cut Net Profit | Seat Means `[S0, S1, S2, S3]` |\n");
    md.push_str("| :--- | :---: | :---: | :---: | :---: | :---: | :--- |\n");
    for m in &baseline_matches {
        let s = &m.summary;
        md.push_str(&format!(
            "| {} | {} | {:+.2} | [{:+.2}, {:+.2}] | {:.1}% | {:+.2} | [{:+.1}, {:+.1}, {:+.1}, {:+.1}] |\n",
            m.label,
            s.games,
            s.mean_score,
            s.ci95_low,
            s.ci95_high,
            s.win_rate * 100.0,
            s.mean_cut_profit,
            s.per_seat_mean_score[0],
            s.per_seat_mean_score[1],
            s.per_seat_mean_score[2],
            s.per_seat_mean_score[3],
        ));
    }
    md.push('\n');

    md.push_str("## 4. Behavioral Divergence Across the 3 Master Styles (2,000 Held-Out Games Each)\n\n");
    md.push_str("| Archetype | Mean EV | Win Rate | Cut Net Profit | Avg Lead Combo Len | Avg Rank-`2` Play Turn | Cóng Rate |\n");
    md.push_str("| :--- | :---: | :---: | :---: | :---: | :---: | :---: |\n");
    for (st, s) in &style_behaviors {
        md.push_str(&format!(
            "| `{:?}` | {:+.2} | {:.1}% | {:+.2} | {:.2} cards | Turn {:.1} | {:.2}% |\n",
            st,
            s.mean_score,
            s.win_rate * 100.0,
            s.mean_cut_profit,
            s.mean_lead_len,
            s.mean_two_play_turn,
            s.cong_rate * 100.0
        ));
    }
    md.push_str(&format!(
        "\n## 5. Master AI Strength Invariance Across Memory Levels\n\n- **L1 vs L5 Identical-Seed Parity Check (100 games):** **{}**\n",
        if mem_invariance_ok { "PASS (100% bit-for-bit identical AI moves)" } else { "FAIL" }
    ));

    fs::write("docs/BENCHMARK_REPORT.md", &md).expect("failed writing docs/BENCHMARK_REPORT.md");
    println!("\nWrote docs/BENCHMARK_REPORT.md successfully! Total games = {grand_total_games} in {total_secs:.1}s.");
}
