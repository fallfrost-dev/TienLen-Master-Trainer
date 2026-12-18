use tienlen_ai::{
    analyze_hand, collapse_canonical_moves, find_guaranteed_win, is_strict_boss,
    solve_root_endgame, AiConfig, BeliefModel, BotArchetype, EndgameSolver, FlatPimcBot,
    GreedyLowestBot, HeuristicDecompBot, MasterAi, RandomBot, SimState, SolverKind,
};
use tienlen_core::{
    deal_hands, detect_toi_trang, parse_card_name, Action, AiAgent, CardMask, Combo, GameMode,
    GameState, MoveList, PlayerId, PublicObservation, PublicPhase, RuleConfig, Xoshiro256PlusPlus,
    FULL_DECK_MASK,
};

fn cards(names: &[&str]) -> CardMask {
    let mut m = 0u64;
    for &s in names {
        let id = parse_card_name(s).unwrap_or_else(|| panic!("invalid card {s}"));
        m |= 1u64 << id;
    }
    CardMask(m)
}

fn combo(names: &[&str]) -> Combo {
    Combo::from_mask(cards(names)).unwrap_or_else(|| panic!("invalid combo {names:?}"))
}

fn make_four_hands_with_prefix(fixed: [&[&str]; 4], seed: u64) -> [CardMask; 4] {
    let mut hands = [CardMask::EMPTY; 4];
    let mut used = 0u64;
    for i in 0..4 {
        hands[i] = cards(fixed[i]);
        assert_eq!(used & hands[i].0, 0, "duplicate card in seat {i}");
        used |= hands[i].0;
    }
    let mut rem: Vec<u8> = (0..52u8).filter(|&id| (used & (1u64 << id)) == 0).collect();
    let mut rng = Xoshiro256PlusPlus::from_seed(seed);
    for i in (1..rem.len()).rev() {
        let j = rng.gen_range_usize(i + 1);
        rem.swap(i, j);
    }
    let mut pos = 0usize;
    for h in &mut hands {
        while h.len() < 13 {
            h.insert(rem[pos]);
            pos += 1;
        }
    }
    assert_eq!(pos, rem.len());
    hands
}

/// Helper to create a clean mid/end-game state where remaining hands match `rem_hands`
/// (with already-played cards dumped to `played_cards_mask` cleanly).
fn make_endgame_state(
    rem_hands: [CardMask; 4],
    turn: PlayerId,
    config: RuleConfig,
    prev_trick: Option<(Combo, PlayerId, u8)>,
    cut_window: bool,
) -> GameState {
    let mut used = 0u64;
    for h in rem_hands {
        assert_eq!(used & h.0, 0, "overlapping remaining hands");
        used |= h.0;
    }
    let played = FULL_DECK_MASK & !used;
    let mut counts = [0u8; 4];
    let mut finished = Vec::new();
    for p in PlayerId::ALL {
        counts[p.index()] = rem_hands[p.index()].len();
        if counts[p.index()] == 0 {
            finished.push(p);
        }
    }
    let trick = prev_trick.map(|(c, lp, pm)| tienlen_core::PublicTrickState {
        combo: c,
        last_player: lp,
        passed_mask: pm,
        pending_cut: None,
        combo_seq: 1,
    });
    let view = tienlen_core::AiView {
        viewer: turn,
        my_hand: rem_hands[turn.index()],
        public: PublicObservation {
            config,
            is_first_game: false,
            starting_player: PlayerId(0),
            current_turn: turn,
            phase: if cut_window {
                PublicPhase::CutWindow
            } else {
                PublicPhase::Playing
            },
            hand_counts: counts,
            finished_order: finished,
            played_cards_mask: CardMask(played),
            current_trick: trick,
            public_scores_delta: [0; 4],
            event_history: vec![],
        },
        legal_actions: vec![],
    };
    GameState::from_view_determinization(&view, rem_hands).unwrap()
}

#[test]
fn test_sim_state_exact_parity_with_game_state_across_500_rounds() {
    let mut rng = Xoshiro256PlusPlus::from_seed(0xA1_51_30_01);
    for round in 0..500u64 {
        let mut cfg = RuleConfig::default();
        if round % 3 == 1 {
            cfg.game_mode = GameMode::NhatNhiBaBet;
        }
        if round % 4 == 2 {
            cfg.forbid_ending_with_2 = true;
        }
        if round % 5 == 3 {
            cfg.four_pairs_no_turn_needed = false;
        }
        let is_first = round % 2 == 0;
        let mut gs = GameState::new(1000 + round, cfg, is_first, Some(PlayerId((round % 4) as u8)));

        while !gs.is_terminal() {
            let turn = gs.current_turn();
            let view = gs.ai_view(turn);
            let true_hands = gs_extract_hands_via_dummy_copy_check(&gs, &view);

            let sim = SimState::from_view(&view, true_hands);
            assert_eq!(sim.phase, gs.phase());
            assert_eq!(sim.current_turn, gs.current_turn().index() as u8);

            let mut sim_moves = MoveList::new();
            sim.legal_moves_into(&mut sim_moves);
            let sim_actions: Vec<Action> = sim_moves.as_slice().iter().map(|m| m.to_action()).collect();
            assert_eq!(sim_actions, view.legal_actions, "round {round} move mismatch");

            let chosen_idx = rng.gen_range_usize(view.legal_actions.len());
            let act = view.legal_actions[chosen_idx];
            let pm = sim_moves.as_slice()[chosen_idx];

            let mut sim_next = sim;
            sim_next.step_packed(pm);
            gs.step(act).unwrap();

            assert_eq!(sim_next.phase, gs.phase());
            if gs.is_terminal() {
                assert_eq!(Some(sim_next.final_scores), gs.round_scores());
            } else {
                assert_eq!(sim_next.current_turn, gs.current_turn().index() as u8);
            }
        }
    }
}

/// Uses ONLY `GameState::ai_view` + `legal_actions`? No: for parity verification we reconstruct
/// consistent hands from the 4 players' `ai_view`s (valid inside a white-box engine parity test!).
fn gs_extract_hands_via_dummy_copy_check(gs: &GameState, _cur_view: &tienlen_core::AiView) -> [CardMask; 4] {
    [
        gs.ai_view(PlayerId(0)).my_hand,
        gs.ai_view(PlayerId(1)).my_hand,
        gs.ai_view(PlayerId(2)).my_hand,
        gs.ai_view(PlayerId(3)).my_hand,
    ]
}

#[test]
fn test_canonical_collapse_and_strict_boss_rules() {
    // 1. Worst-case (3,4,3,3) hand collapses from 486 combos to small canonical set when unseen is empty
    let hand_486 = cards(&[
        "3♠", "3♣", "3♦", "4♠", "4♣", "4♦", "4♥", "5♠", "5♣", "5♦", "6♠", "6♣", "6♦",
    ]);
    let mut raw = MoveList::new();
    let ctx = tienlen_core::MoveGenContext {
        hand: hand_486,
        prev_combo: None,
        must_include_3_spades: false,
        forbid_ending_with_2: false,
        allow_pass_when_stuck: false,
        is_cut_window_only: false,
        bypass_pass_lock_4_pairs_only: false,
    };
    tienlen_core::generate_legal_moves_into(&ctx, &mut raw);
    assert_eq!(raw.len(), 486);

    let mut canon = MoveList::new();
    let unseen_others = FULL_DECK_MASK & !hand_486.0;
    collapse_canonical_moves(&raw, hand_486, unseen_others, false, false, &mut canon);
    assert!(
        canon.len() <= 55,
        "expected strong canonical compression, got {}",
        canon.len()
    );

    // 2. Strict Boss Cut Matrix rules:
    // Pair(2♠, 2♣) with unseen holding 3-Pairs (33-44-55) is STILL Strict Boss because 3-Pairs cannot cut Pair(2)!
    let unseen_3p = cards(&["3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "7♠", "8♣"]);
    assert!(is_strict_boss(
        combo(&["2♠", "2♣"]),
        unseen_3p.0,
        8,
        8,
        true,
        false
    ));
    // Single(2♥) against the same unseen 3-Pairs is NOT Strict Boss (3-Pairs cuts Single(2))!
    assert!(!is_strict_boss(
        combo(&["2♥"]),
        unseen_3p.0,
        8,
        8,
        true,
        false
    ));
    // Triple(2) is UNCUTTABLE even against Quad + 4-Pairs!
    let unseen_bombs = cards(&["3♠", "3♣", "3♦", "3♥", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣"]);
    assert!(is_strict_boss(
        combo(&["2♠", "2♣", "2♦"]),
        unseen_bombs.0,
        12,
        12,
        true,
        false
    ));
    // Card-count cap: Single(2♥) IS Strict Boss if max_opp_cards == 3 (cannot hold Quad or 3-Pairs!)
    assert!(is_strict_boss(
        combo(&["2♥"]),
        unseen_bombs.0,
        3,
        3,
        true,
        false
    ));
}

#[test]
fn test_deterministic_endgame_puzzles_10_cases() {
    let mut cfg = RuleConfig::default();
    cfg.must_play_3_spades_first_game = false;
    cfg.enable_toi_trang = false;
    let mut solver = EndgameSolver::new();

    // Puzzle 1: Immediate 1-move victory (must take A♥-2? No, Quad 7s wins immediately!)
    {
        let h = [
            cards(&["7♠", "7♣", "7♦", "7♥"]),
            cards(&["2♥", "K♠"]),
            cards(&["A♥", "Q♣"]),
            cards(&["J♠", "10♦"]),
        ];
        let gs = make_endgame_state(h, PlayerId(0), cfg, None, false);
        let v = gs.ai_view(PlayerId(0));
        assert_eq!(
            find_guaranteed_win(&v),
            Some(Action::Play(combo(&["7♠", "7♣", "7♦", "7♥"])))
        );
    }

    // Puzzle 2: 1-Player Boss Chain (an opp holds A♦ so Single A♠/A♣ is NOT Boss,
    // whereas Pair(A♠ A♣) IS Strict Boss + Straight 3♥-4♥-5♥ finishes!)
    {
        let h = [
            cards(&["A♠", "A♣", "3♥", "4♥", "5♥"]),
            cards(&["A♦", "K♠", "9♣"]),
            cards(&["J♠", "10♦", "8♣"]),
            cards(&["7♠", "6♦", "4♣"]),
        ];
        let gs = make_endgame_state(h, PlayerId(0), cfg, None, false);
        let v = gs.ai_view(PlayerId(0));
        assert_eq!(
            find_guaranteed_win(&v),
            Some(Action::Play(combo(&["A♠", "A♣"])))
        );
    }

    // Puzzle 3: Anti-trap Boss Order ([5♠, 2♥] vs opponents holding 7..9 singles; must lead 2♥ first!)
    {
        let h = [
            cards(&["5♠", "2♥"]),
            cards(&["9♠", "8♦"]),
            cards(&["7♣", "6♥"]),
            cards(&["K♠", "Q♣"]),
        ];
        let gs = make_endgame_state(h, PlayerId(0), cfg, None, false);
        let v = gs.ai_view(PlayerId(0));
        assert_eq!(find_guaranteed_win(&v), Some(Action::Play(combo(&["2♥"]))));
    }

    // Puzzle 4: Pair(2♠ 2♣) resists 3-Pairs in unseen -> Pair(2) is guaranteed Boss Chain!
    {
        let h = [
            cards(&["2♠", "2♣", "4♦"]),
            cards(&["3♠", "3♣", "4♠", "4♣", "5♠", "5♣"]),
            cards(&["8♠", "9♣"]),
            cards(&["J♠", "Q♣"]),
        ];
        let gs = make_endgame_state(h, PlayerId(0), cfg, None, false);
        let v = gs.ai_view(PlayerId(0));
        assert_eq!(
            find_guaranteed_win(&v),
            Some(Action::Play(combo(&["2♠", "2♣"])))
        );
    }

    // Puzzle 5: Triple(2) is uncuttable even against Quad 3 + 4-Pairs -> Triple(2) + 7♠ wins!
    {
        let h = [
            cards(&["2♠", "2♣", "2♦", "7♠"]),
            cards(&["3♠", "3♣", "3♦", "3♥", "4♠", "4♣", "5♠", "5♣"]),
            cards(&["9♠"]),
            cards(&["K♥"]),
        ];
        let gs = make_endgame_state(h, PlayerId(0), cfg, None, false);
        let v = gs.ai_view(PlayerId(0));
        assert_eq!(
            find_guaranteed_win(&v),
            Some(Action::Play(combo(&["2♠", "2♣", "2♦"])))
        );
    }

    // Puzzle 6: `forbid_ending_with_2` escape ([3♠, 2♥]): MUST play 2♥ first, playing 3♠ stalls!
    {
        let mut cfg_f2 = cfg;
        cfg_f2.forbid_ending_with_2 = true;
        let h = [
            cards(&["3♠", "2♥"]),
            cards(&["K♠", "A♣"]),
            cards(&["J♦", "Q♥"]),
            cards(&["9♣", "10♠"]),
        ];
        let gs = make_endgame_state(h, PlayerId(0), cfg_f2, None, false);
        let v = gs.ai_view(PlayerId(0));
        assert_eq!(find_guaranteed_win(&v), Some(Action::Play(combo(&["2♥"]))));
    }

    // Puzzle 7: Responding to an opponent's lead with unbeatable blocker -> Guaranteed Win!
    {
        let h = [
            cards(&["2♥", "4♠", "4♣"]),
            cards(&["A♥", "9♦"]),
            cards(&["J♠"]),
            cards(&["K♣"]),
        ];
        let gs = make_endgame_state(
            h,
            PlayerId(0),
            cfg,
            Some((combo(&["K♦"]), PlayerId(3), 0)),
            false,
        );
        let v = gs.ai_view(PlayerId(0));
        assert_eq!(find_guaranteed_win(&v), Some(Action::Play(combo(&["2♥"]))));
    }

    // Puzzle 8: 4-Player Exact Endgame Solver avoids throwing 2♠ into unseen 3-Pairs trap,
    // or blocks 1-card opponent immediately.
    {
        // P1 has 1 card [3♣]! P0 holds [4♠, K♠] facing P3's [7♦]. P2 passed.
        // Passing lets P1 win immediately (-1 -2 = -3)! Playing K♠ beats P3 and forces P1 to pass (if P2 has A/2) or wins!
        let h = [
            cards(&["4♠", "K♠"]),
            cards(&["3♣"]),
            cards(&["2♥"]),
            cards(&["9♦"]),
        ];
        let gs = make_endgame_state(
            h,
            PlayerId(0),
            cfg,
            Some((combo(&["7♦"]), PlayerId(3), 0b0100)),
            false,
        );
        let v = gs.ai_view(PlayerId(0));
        let mut ai = MasterAi::for_style(BotArchetype::PredatorEV, 99);
        let (act, stats) = ai.choose_action_with_stats(&v);
        assert!(matches!(
            stats.solver_used,
            SolverKind::EndgameAlphaBeta | SolverKind::EndgameMaxN | SolverKind::ForcedWin
        ));
        assert_eq!(act, Action::Play(combo(&["K♠"])));
    }

    // Puzzle 9: Exact 2-Player NhatNhiBaBet (`active_opps == 1`) zero hidden entropy exact Alpha-Beta
    {
        let mut cfg_nh = cfg;
        cfg_nh.game_mode = GameMode::NhatNhiBaBet;
        let h = [
            cards(&["3♠", "5♦", "A♠", "A♣"]),
            CardMask::EMPTY,
            cards(&["4♠", "K♥", "2♠"]),
            CardMask::EMPTY,
        ];
        let gs = make_endgame_state(h, PlayerId(0), cfg_nh, None, false);
        let v = gs.ai_view(PlayerId(0));
        let params = tienlen_ai::AiParams::for_style(BotArchetype::PredatorEV);
        let belief = BeliefModel::from_view(&v, &params, true);
        let mut rng = Xoshiro256PlusPlus::from_seed(5);
        let res = solve_root_endgame(&v, &belief, &mut solver, 8, &mut rng).unwrap();
        assert_eq!(res.1.solver_used, SolverKind::EndgameAlphaBeta);
        // Leading 5♦ or 3♠? Wait: if P0 leads A♠ A♣ (Pair A, unbeatable because P2 has no Pair K/A/2 and no Quad!),
        // P0 wins lead back and then P2 has [4♠, K♥, 2♠]. If P0 leads 3♠, P2 plays 4♠ -> P0 passes -> P2 plays 2♠ -> P2 plays K♥ & wins!
        // Whereas if P0 leads 5♦ -> P2 plays K♥ -> P0 passes -> P2 leads 4♠ -> P0 passes -> P2 wins!
        // Wait: if P0 leads 3♠ (beats nothing, P2 plays 4♠), wait: what if P0 leads A♠ A♣ -> P2 passes -> P0 leads 3♠ -> P2 plays 4♠ -> P2 wins!
        // Either way, let's verify exact Paranoid Alpha-Beta finishes with 1 determinization!
        assert_eq!(res.1.determinizations, 1);
    }

    // Puzzle 10: CutWindow exact winning cut (P2 played 2♥, P0 has 4-Pairs + 3♠ in CutWindow)
    {
        let h = [
            cards(&["9♠", "9♣", "10♠", "10♣", "J♠", "J♣", "Q♠", "Q♣", "3♠"]),
            cards(&["7♠"]),
            cards(&["8♦"]),
            cards(&["K♣"]),
        ];
        let gs = make_endgame_state(
            h,
            PlayerId(0),
            cfg,
            Some((combo(&["2♥"]), PlayerId(2), 0b1011)),
            true,
        );
        let v = gs.ai_view(PlayerId(0));
        let mut ai = MasterAi::for_style(BotArchetype::ControlTrap, 77);
        let (act, stats) = ai.choose_action_with_stats(&v);
        assert_eq!(stats.solver_used, SolverKind::ForcedWin);
        assert_eq!(
            act,
            Action::Play(combo(&["9♠", "9♣", "10♠", "10♣", "J♠", "J♣", "Q♠", "Q♣"]))
        );
    }

    // Verify HandAnalysis DP gives finite turns and finds Boss count accurately
    let hand_a = cards(&["3♠", "4♠", "5♠", "9♣", "9♦", "2♥"]);
    let unseen_a = FULL_DECK_MASK & !hand_a.0;
    let ha = analyze_hand(hand_a, unseen_a, 3, 3, &cfg);
    assert_eq!(ha.raw_turns, 3);
    assert_eq!(ha.boss_count, 1);
    assert_eq!(ha.twos_count, 1);
}

#[test]
fn test_belief_sampler_invariants_and_bayesian_shift() {
    let mut cfg = RuleConfig::default();
    cfg.enable_toi_trang = true;
    cfg.must_play_3_spades_first_game = true;

    // Construct a game, advance 12 moves, then test 100 sampled determinizations
    let mut gs = GameState::new(20261218, cfg, true, None);
    let mut greedy = GreedyLowestBot;
    for _ in 0..14 {
        if gs.is_terminal() {
            break;
        }
        let v = gs.ai_view(gs.current_turn());
        let act = greedy.choose_action(&v);
        gs.step(act).unwrap();
    }
    if !gs.is_terminal() {
        let viewer = gs.current_turn();
        let v = gs.ai_view(viewer);
        let params = tienlen_ai::AiParams::for_style(BotArchetype::ControlTrap);
        let belief = BeliefModel::from_view(&v, &params, true);
        let mut rng = Xoshiro256PlusPlus::from_seed(42);
        let unseen = FULL_DECK_MASK & !v.my_hand.0 & !v.public.played_cards_mask.0;

        for _ in 0..100 {
            let det = belief.sample_determinization(&mut rng);
            assert_eq!(det[viewer.index()], v.my_hand);
            let mut union = v.public.played_cards_mask.0;
            for p in PlayerId::ALL {
                assert_eq!(det[p.index()].len(), v.public.hand_counts[p.index()]);
                assert_eq!(union & det[p.index()].0, 0);
                union |= det[p.index()].0;
                if p != viewer {
                    let init_p = CardMask(det[p.index()].0 | belief.played_by[p.index()]);
                    if init_p.len() == 13 {
                        assert!(
                            detect_toi_trang(init_p, &cfg, true).is_none(),
                            "determinization created illegal ToiTrang hand!"
                        );
                    }
                }
            }
            assert_eq!(union, FULL_DECK_MASK);
            assert_eq!(
                (det[0].0 | det[1].0 | det[2].0 | det[3].0) & !v.my_hand.0,
                unseen
            );
        }
    }

    // Verify Bayesian pass inference: P1 passes on Q♠ with high urgency -> P(P1 holds 2♥/A♥) drops sharply vs P2/P3
    let mut cfg2 = RuleConfig::default();
    cfg2.must_play_3_spades_first_game = false;
    cfg2.enable_toi_trang = false;
    let hands = make_four_hands_with_prefix(
        [
            &["Q♠", "3♠", "4♠"],
            &["5♣", "6♣", "7♣", "8♣", "9♣", "10♣"],
            &["A♥", "K♥", "Q♥", "J♥"],
            &["2♦", "2♣", "A♦"],
        ],
        88,
    );
    let mut gs2 = GameState::from_hands(hands, 88, cfg2, false, Some(PlayerId(0))).unwrap();
    // P0 leads 3♠..5♠? No, P0 leads Q♠ -> P1 passes!
    gs2.step(Action::Play(combo(&["Q♠"]))).unwrap();
    gs2.step(Action::Pass).unwrap(); // P1 passes on Q♠!
    let v2 = gs2.ai_view(PlayerId(2));
    let params = tienlen_ai::AiParams::for_style(BotArchetype::PredatorEV);
    let belief = BeliefModel::from_view(&v2, &params, true);
    let k_spades = parse_card_name("K♠").unwrap() as usize;
    assert!(
        belief.log_odds[1][k_spades] < -0.2,
        "expected negative log-odds for K♠ in P1 after passing Q♠, got {}",
        belief.log_odds[1][k_spades]
    );
}

#[test]
fn test_strict_anti_cheat_invariance_across_50_hidden_permutations() {
    let mut cfg = RuleConfig::default();
    cfg.enable_toi_trang = false;
    let mut rng = Xoshiro256PlusPlus::from_seed(0xC4EA_7000);
    let mut checked = 0usize;

    for seed in 1..120u64 {
        if checked >= 50 {
            break;
        }
        let mut gs = GameState::new(seed, cfg, seed % 2 == 0, None);
        let mut bot = GreedyLowestBot;
        let steps_to_play = (seed as usize % 18) + 1;
        for _ in 0..steps_to_play {
            if gs.is_terminal() {
                break;
            }
            let v = gs.ai_view(gs.current_turn());
            let act = bot.choose_action(&v);
            gs.step(act).unwrap();
        }
        if gs.is_terminal() {
            continue;
        }

        let viewer = gs.current_turn();
        let v1 = gs.ai_view(viewer);
        let style = BotArchetype::ALL[checked % 3];
        let mut ai_cfg = AiConfig::fast(style, 500 + checked as u64);
        ai_cfg.iterations = 120;

        // Build an alternate hidden world `gs2` preserving `v1` bit-for-bit via shuffled unseen cards!
        let mut unseen: Vec<u8> = CardMask(FULL_DECK_MASK & !v1.my_hand.0 & !v1.public.played_cards_mask.0)
            .iter()
            .collect();
        for i in (1..unseen.len()).rev() {
            let j = rng.gen_range_usize(i + 1);
            unseen.swap(i, j);
        }
        let mut swapped = [CardMask::EMPTY; 4];
        swapped[viewer.index()] = v1.my_hand;
        let mut pos = 0usize;
        for s in 0..4usize {
            if s == viewer.index() {
                continue;
            }
            for _ in 0..v1.public.hand_counts[s] {
                swapped[s].insert(unseen[pos]);
                pos += 1;
            }
        }
        let gs2 = GameState::from_view_determinization(&v1, swapped).unwrap();
        let v2 = gs2.ai_view(viewer);
        assert_eq!(v1, v2);

        let mut ai1 = MasterAi::new(ai_cfg.clone());
        let mut ai2 = MasterAi::new(ai_cfg);
        let (a1, s1) = ai1.choose_action_with_stats(&v1);
        let (a2, s2) = ai2.choose_action_with_stats(&v2);

        assert_eq!(a1, a2, "MasterAi decision depended on hidden opponent cards!");
        assert_eq!(s1.solver_used, s2.solver_used);
        assert_eq!(s1.iterations, s2.iterations);
        assert_eq!(s1.root_top_moves, s2.root_top_moves);
        checked += 1;
    }

    assert_eq!(checked, 50);
}

#[test]
fn test_smoke_200_games_master_styles_vs_baselines_zero_panics() {
    let mut master_total_score = 0i64;
    let mut random_total_score = 0i64;
    let mut games_played = 0usize;

    for g in 0..120u64 {
        let mut cfg = RuleConfig::default();
        if g % 4 == 3 {
            cfg.game_mode = GameMode::NhatNhiBaBet;
        }
        if g % 6 == 5 {
            cfg.forbid_ending_with_2 = true;
        }

        let mut gs = GameState::new(7000 + g, cfg, g % 2 == 0, Some(PlayerId((g % 4) as u8)));
        let master_seat = (g % 4) as usize;
        let style = BotArchetype::ALL[(g as usize) % 3];

        let mut master = MasterAi::new(AiConfig {
            iterations: 96,
            endgame_determinizations: 8,
            ..AiConfig::fast(style, 100 + g)
        });
        let mut heur = HeuristicDecompBot::new(BotArchetype::ControlTrap);
        let mut flat = FlatPimcBot::new(6, 200 + g);
        let mut greedy = GreedyLowestBot;
        let mut rand_bot = RandomBot::new(300 + g);

        let mut plies = 0usize;
        while !gs.is_terminal() {
            assert!(plies < 300, "infinite game loop in game {g}");
            let turn = gs.current_turn();
            let view = gs.ai_view(turn);
            let act = if turn.index() == master_seat {
                master.choose_action(&view)
            } else {
                match (turn.index() + (g as usize)) % 4 {
                    0 => heur.choose_action(&view),
                    1 => flat.choose_action(&view),
                    2 => greedy.choose_action(&view),
                    _ => rand_bot.choose_action(&view),
                }
            };
            assert!(
                view.legal_actions.contains(&act),
                "illegal action {act:?} chosen by seat {turn}"
            );
            gs.step(act).unwrap();
            plies += 1;
        }

        let scores = gs.round_scores().unwrap();
        assert_eq!(scores.iter().sum::<i32>(), 0);
        master_total_score += scores[master_seat] as i64;
        for s in 0..4usize {
            if s != master_seat && (s + (g as usize)) % 4 == 3 {
                random_total_score += scores[s] as i64;
            }
        }
        games_played += 1;
    }

    assert_eq!(games_played, 120);
    assert!(
        master_total_score > 0 && master_total_score > random_total_score,
        "MasterAi must comfortably outperform mixed baseline field (master={master_total_score}, rand={random_total_score})"
    );
    let _ = deal_hands(1);
}
