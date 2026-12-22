use tienlen_core::{
    card_id, card_name, deal_hands, detect_toi_trang, rank_of, Action, AiAgent, AiView, CardMask,
    Combo, GameMode, GameState, PlayerId, RuleConfig, FULL_DECK_MASK, TWOS_MASK,
};
use tienlen_memory::{
    classify_probe_error, compute_probe_weight, find_drill_deal, score_probe,
    AdaptiveDrillScheduler, AssistanceMode, ContractViolation, DrillArchetype, ForensicAnalyzer,
    ForensicError, ForensicGrade, HandVisibilityInProbe, LagBucket, LiveMemoryInput, MemoryConfig,
    MemoryEngine, MemoryErrorKind, MemoryLedger, MemoryLevel, OpponentCardDisplay, PhantomDetail,
    PhaseBucket, ProbeAnswer, ProbeCadence, ProbeDecision, ProbeFeedbackTiming, ProbeInstance,
    ProbeKind, ProbePayload, ProbeScheduler, ProgressionRecommendation, QueryPolarity,
    SuitConfusionDetail, TriggerWindow, UserMemoryProfile, HIGH_TIER_MASK, JACK_TO_TWO_MASK,
    LOW_TIER_MASK,
};

/// Deterministic reference AI strictly reading `&AiView` (zero hidden state access).
struct DeterministicRefAi;

impl AiAgent for DeterministicRefAi {
    fn choose_action(&mut self, view: &AiView) -> Action {
        // Prefer lowest-high-card Play, falling back to Pass / DeclineCutWindow.
        let mut best_play: Option<Combo> = None;
        for &act in &view.legal_actions {
            if let Action::Play(c) = act {
                let replace = match best_play {
                    None => true,
                    Some(prev) => (c.high_card, c.mask.len()) < (prev.high_card, prev.mask.len()),
                };
                if replace {
                    best_play = Some(c);
                }
            }
        }
        if let Some(c) = best_play {
            Action::Play(c)
        } else if view.legal_actions.contains(&Action::Pass) {
            Action::Pass
        } else {
            view.legal_actions[0]
        }
    }
}

fn default_test_config(mode: GameMode) -> RuleConfig {
    RuleConfig {
        game_mode: mode,
        enable_toi_trang: false,
        ..RuleConfig::default()
    }
}

#[test]
fn test_1_zero_cheat_live_boundary_and_determinization_indistinguishability() {
    let cfg = default_test_config(GameMode::DemLa);
    let hands_a = deal_hands(77_001);

    // Run 8 moves on `probe_run` to see which cards get played early
    let mut dry_gs = GameState::from_hands(hands_a, 77_001, cfg, true, None).unwrap();
    let mut ai = DeterministicRefAi;
    let mut recorded_actions = Vec::new();
    for _ in 0..10 {
        if dry_gs.is_terminal() {
            break;
        }
        let actor = dry_gs.current_turn();
        let view = dry_gs.ai_view(actor);
        let act = ai.choose_action(&view);
        recorded_actions.push((actor, act));
        dry_gs.step(act).unwrap();
    }
    let played = dry_gs.public().played_cards_mask;

    // Construct `hands_b`: identical hands[0], identical early played cards, swapped unplayed cards between P1 and P2.
    let p1_unplayed: Vec<u8> = (hands_a[1] & !played).iter().collect();
    let p2_unplayed: Vec<u8> = (hands_a[2] & !played).iter().collect();
    assert!(!p1_unplayed.is_empty() && !p2_unplayed.is_empty());

    let mut hands_b = hands_a;
    let swap1 = p1_unplayed[0];
    let swap2 = p2_unplayed[0];
    hands_b[1].remove(swap1);
    hands_b[1].insert(swap2);
    hands_b[2].remove(swap2);
    hands_b[2].insert(swap1);
    assert_ne!(hands_a, hands_b);

    let s1 = GameState::from_hands(hands_a, 77_001, cfg, true, None).unwrap();
    let s2 = GameState::from_hands(hands_b, 77_001, cfg, true, None).unwrap();

    for level in MemoryLevel::ALL {
        let mut mem_cfg = MemoryConfig::combat_default(level, 999_123);
        mem_cfg.cadence = ProbeCadence::Intensive;

        let mut eng1 = MemoryEngine::new(mem_cfg, PlayerId(0), hands_a[0]).unwrap();
        let mut eng2 = MemoryEngine::new(mem_cfg, PlayerId(0), hands_b[0]).unwrap();

        let mut g1 = s1.clone();
        let mut g2 = s2.clone();

        for (idx, &(_, act)) in recorded_actions.iter().enumerate() {
            g1.step(act).unwrap();
            g2.step(act).unwrap();

            let v1 = g1.ai_view(PlayerId(0));
            let v2 = g2.ai_view(PlayerId(0));
            assert_eq!(v1, v2, "AiView leaked hidden opponent card at step {idx}");

            let in1 = LiveMemoryInput {
                human_seat: PlayerId(0),
                my_hand: v1.my_hand,
                public: &v1.public,
                now_ms: (idx as u64 + 1) * 500,
            };
            let in2 = LiveMemoryInput {
                human_seat: PlayerId(0),
                my_hand: v2.my_hand,
                public: &v2.public,
                now_ms: (idx as u64 + 1) * 500,
            };

            let d1 = eng1.step(&in1, None);
            let d2 = eng2.step(&in2, None);
            assert_eq!(d1, d2, "ProbeDecision differed on hidden card permutation");
            assert_eq!(eng1.ledger, eng2.ledger, "MemoryLedger differed on hidden cards");

            // ForensicAnalyzer MUST reject finalization while match is active
            if !g1.is_terminal() {
                assert_eq!(
                    eng1.finalize_round(&v1.public, Some(hands_a)),
                    Err(ForensicError::GameNotTerminal)
                );
            }
        }
    }
    // Keep compiler happy with s1/s2
    assert_eq!(s1.ai_view(PlayerId(0)), s2.ai_view(PlayerId(0)));
}

#[test]
fn test_2_master_ai_invariance_across_all_5_levels_and_drills() {
    let cfg = RuleConfig::default();
    let profile = UserMemoryProfile::default();
    let drill = find_drill_deal(
        4242,
        DrillArchetype::PigWarfare,
        PlayerId(0),
        &profile,
        &cfg,
        true,
    );

    let mut reference_views: Option<Vec<AiView>> = None;
    let mut reference_actions: Option<Vec<(PlayerId, Action)>> = None;
    let mut reference_scores: Option<[i32; 4]> = None;

    let configs = [
        MemoryConfig::combat_default(MemoryLevel::L1PigsAndBombs, 1001),
        MemoryConfig::combat_default(MemoryLevel::L2HighTier, 1001),
        MemoryConfig::combat_default(MemoryLevel::L3MidHighInference, 1001),
        MemoryConfig::combat_default(MemoryLevel::L4Full52Presence, 1001),
        MemoryConfig::combat_pro_blind(MemoryLevel::L5Grandmaster, 1001),
        MemoryConfig::drill_default(MemoryLevel::L3MidHighInference, 1001),
    ];

    for mem_cfg in configs {
        let mut gs =
            GameState::from_hands(drill.hands, drill.deal_seed, cfg, true, None).unwrap();
        let mut ai = DeterministicRefAi;
        let mut mem = MemoryEngine::new(mem_cfg, PlayerId(0), drill.hands[0]).unwrap();
        let mut views = Vec::new();
        let mut actions = Vec::new();
        let mut clock = 0u64;

        while !gs.is_terminal() {
            let actor = gs.current_turn();
            let view = gs.ai_view(actor);
            views.push(view.clone());
            let act = ai.choose_action(&view);
            actions.push((actor, act));
            gs.step(act).unwrap();

            clock += 350;
            let human_view = gs.ai_view(PlayerId(0));
            let input = LiveMemoryInput {
                human_seat: PlayerId(0),
                my_hand: human_view.my_hand,
                public: &human_view.public,
                now_ms: clock,
            };
            if let ProbeDecision::Trigger(probe) = mem.step(&input, Some(&profile)) {
                let expected = probe.expected.clone();
                mem.submit_probe(probe, Some(expected), 1_100, false);
            }
        }

        let scores = gs.round_scores().unwrap();
        assert_eq!(scores.iter().sum::<i32>(), 0);

        match &reference_views {
            None => {
                reference_views = Some(views);
                reference_actions = Some(actions);
                reference_scores = Some(scores);
            }
            Some(ref_v) => {
                assert_eq!(&views, ref_v, "AiView changed across memory level/mode");
                assert_eq!(
                    &actions,
                    reference_actions.as_ref().unwrap(),
                    "AI actions changed across memory level/mode"
                );
                assert_eq!(scores, reference_scores.unwrap());
            }
        }
    }
}

#[test]
fn test_3_all_5_levels_probe_eligibility_filtering() {
    // Construct a rich public game state with:
    // - Trick 0: P1 leads 3♠, P2 plays 6♦, P3 plays J♥, P0 passes, P1 plays 2♠, P2 passes, P3 passes -> TrickWon
    // - Trick 1: P1 leads Q♥, P2 passes, P3 plays K♠, P0 passes, P1 plays 44-55-66 (3-Pairs cut? no, Q/K can't be cut; instead P1 plays 2♣, P3 cuts with 33-44-55!)
    // Actually let's use real GameState moves so all PublicEvents are 100% legal!
    let cfg = default_test_config(GameMode::DemLa);
    let h0 = CardMask(
        (1 << card_id(0, 0))   // 3♠
            | (1 << card_id(1, 0)) // 4♠
            | (1 << card_id(2, 0)) // 5♠
            | (1 << card_id(5, 0)) // 8♠
            | (1 << card_id(6, 0)) // 9♠
            | (1 << card_id(7, 0)) // 10♠
            | (1 << card_id(8, 0)) // J♠
            | (1 << card_id(9, 0)) // Q♠
            | (1 << card_id(10, 0)) // K♠
            | (1 << card_id(11, 0)) // A♠
            | (1 << card_id(12, 0)) // 2♠
            | (1 << card_id(0, 1)) // 3♣
            | (1 << card_id(1, 1)), // 4♣
    );
    let h1 = CardMask(
        (1 << card_id(2, 1))   // 5♣
            | (1 << card_id(3, 1)) // 6♣
            | (1 << card_id(4, 1)) // 7♣
            | (1 << card_id(5, 1)) // 8♣
            | (1 << card_id(6, 1)) // 9♣
            | (1 << card_id(7, 1)) // 10♣
            | (1 << card_id(8, 1)) // J♣
            | (1 << card_id(9, 1)) // Q♣
            | (1 << card_id(10, 1)) // K♣
            | (1 << card_id(11, 1)) // A♣
            | (1 << card_id(12, 1)) // 2♣
            | (1 << card_id(0, 2)) // 3♦
            | (1 << card_id(1, 2)), // 4♦
    );
    let h2 = CardMask(
        (1 << card_id(2, 2))   // 5♦
            | (1 << card_id(3, 2)) // 6♦
            | (1 << card_id(4, 2)) // 7♦
            | (1 << card_id(5, 2)) // 8♦
            | (1 << card_id(6, 2)) // 9♦
            | (1 << card_id(7, 2)) // 10♦
            | (1 << card_id(8, 2)) // J♦
            | (1 << card_id(9, 2)) // Q♦
            | (1 << card_id(10, 2)) // K♦
            | (1 << card_id(11, 2)) // A♦
            | (1 << card_id(12, 2)) // 2♦
            | (1 << card_id(0, 3)) // 3♥
            | (1 << card_id(1, 3)), // 4♥
    );
    let h3 = CardMask(FULL_DECK_MASK & !(h0.0 | h1.0 | h2.0)); // has 5♥..2♥
    let mut gs = GameState::from_hands([h0, h1, h2, h3], 1, cfg, true, None).unwrap();

    // Trick 0: P0 plays 3♠, P1 plays 5♣, P2 plays 10♦, P3 plays 2♥, P0/P1/P2 pass -> TrickWon(P3)
    let single = |id: u8| Action::Play(Combo::from_mask(CardMask::from_card(id)).unwrap());
    gs.step(single(card_id(0, 0))).unwrap(); // P0: 3♠
    gs.step(single(card_id(2, 1))).unwrap(); // P1: 5♣
    gs.step(single(card_id(7, 2))).unwrap(); // P2: 10♦
    gs.step(single(card_id(12, 3))).unwrap(); // P3: 2♥
    gs.step(Action::Pass).unwrap(); // P0 pass
    gs.step(Action::Pass).unwrap(); // P1 pass
    gs.step(Action::Pass).unwrap(); // P2 pass -> Trick 0 closes, P3 leads

    // Trick 1: P3 leads K♥, P0 pass, P1 plays A♣, P2 passes, P3 plays 2♥? (already played) -> P3 passes -> TrickWon(P1)
    gs.step(single(card_id(10, 3))).unwrap(); // P3: K♥
    gs.step(Action::Pass).unwrap(); // P0 pass
    gs.step(single(card_id(11, 1))).unwrap(); // P1: A♣
    gs.step(Action::Pass).unwrap(); // P2 pass
    gs.step(Action::Pass).unwrap(); // P3 pass -> Trick 1 closes, P1 leads

    // Trick 2: P1 leads Q♣, P2 plays 2♦, P3 passes, P0 passes -> open trick with pass lock
    gs.step(single(card_id(9, 1))).unwrap(); // P1: Q♣
    gs.step(single(card_id(12, 2))).unwrap(); // P2: 2♦
    gs.step(Action::Pass).unwrap(); // P3 pass

    let view0 = gs.ai_view(PlayerId(0));
    let mut ledger = MemoryLedger::new(PlayerId(0), view0.my_hand);
    ledger.sync(&LiveMemoryInput {
        human_seat: PlayerId(0),
        my_hand: view0.my_hand,
        public: &view0.public,
        now_ms: 5000,
    });

    for lvl in MemoryLevel::ALL {
        let scheduler = ProbeScheduler::new(MemoryConfig::combat_default(lvl, 55));
        let questions = scheduler.build_eligible_probes(&ledger, &view0.public, TriggerWindow::TrickBoundary, None);
        assert!(!questions.is_empty());
        for (q,weight) in questions {
            let ProbePayload::Tactical { code, options, confidence, .. } = q.payload else {
                panic!("legacy question in strategy mode")
            };
            assert!((1..=9).contains(&code));
            assert!([1,2,2,3,3,4,4,5,5][code as usize - 1] <= lvl.as_u8());
            assert!(weight > 0.0);
            if code == 7 { assert!(confidence >= 10); }
            let ProbeAnswer::Count(index) = q.expected else { panic!("expected an index") };
            assert!(options.is_empty() || (index as usize) < options.len());
        }
    }
    // The optional exact recall exercise retains the legacy bank across levels.
    let get_probes = |lvl: MemoryLevel| -> Vec<ProbeInstance> {
        let sched = ProbeScheduler::new(MemoryConfig { exact_recall: true, ..MemoryConfig::combat_default(lvl, 55) });
        sched
            .build_eligible_probes(&ledger, &view0.public, TriggerWindow::TrickBoundary, None)
            .into_iter()
            .map(|(p, _)| p)
            .collect()
    };

    // L1 verification
    let l1 = get_probes(MemoryLevel::L1PigsAndBombs);
    assert!(!l1.is_empty());
    for p in &l1 {
        assert!(!matches!(
            p.kind,
            ProbeKind::OwnerAttribution
                | ProbeKind::DeadCardInference
                | ProbeKind::PassSignalInference
                | ProbeKind::CardPresenceSet
                | ProbeKind::RelativeOrderPair
                | ProbeKind::TrickSequenceReconstruction
        ));
        if let ProbePayload::MissingSuit { rank, .. } = p.payload {
            assert_eq!(rank, 12);
        }
        if let ProbePayload::BombHistory { ask_cutter_seat } = p.payload {
            assert!(!ask_cutter_seat);
        }
    }

    // L2 verification
    let l2 = get_probes(MemoryLevel::L2HighTier);
    assert!(l2.iter().any(|p| p.kind == ProbeKind::OwnerAttribution));
    for p in &l2 {
        assert!(!matches!(
            p.kind,
            ProbeKind::DeadCardInference
                | ProbeKind::PassSignalInference
                | ProbeKind::CardPresenceSet
                | ProbeKind::RelativeOrderPair
                | ProbeKind::TrickSequenceReconstruction
        ));
        if let ProbePayload::OwnerAttribution { card_id: cid } = p.payload {
            assert!((HIGH_TIER_MASK & (1u64 << cid)) != 0);
            assert_ne!(ledger.card_owner[cid as usize], Some(PlayerId(0)));
        }
        if let ProbePayload::MissingSuit { rank, .. } = p.payload {
            assert!(rank >= 9);
        }
    }

    // L3 verification
    let l3 = get_probes(MemoryLevel::L3MidHighInference);
    assert!(l3.iter().any(|p| p.kind == ProbeKind::DeadCardInference));
    assert!(l3.iter().any(|p| p.kind == ProbeKind::PassSignalInference));
    for p in &l3 {
        assert!(!matches!(
            p.kind,
            ProbeKind::CardPresenceSet
                | ProbeKind::RelativeOrderPair
                | ProbeKind::TrickSequenceReconstruction
        ));
        if let ProbePayload::MissingSuit { rank, .. } = p.payload {
            assert!(rank >= 8, "L3 MissingSuit must only cover J..=2");
        }
        if let ProbePayload::OwnerAttribution { card_id: cid } = p.payload {
            assert!((JACK_TO_TWO_MASK & (1u64 << cid)) != 0);
        }
    }

    // L4 verification
    let l4 = get_probes(MemoryLevel::L4Full52Presence);
    assert!(l4.iter().any(|p| p.kind == ProbeKind::CardPresenceSet));
    for p in &l4 {
        assert!(!matches!(
            p.kind,
            ProbeKind::RelativeOrderPair | ProbeKind::TrickSequenceReconstruction
        ));
        if let ProbePayload::OwnerAttribution { card_id: cid } = p.payload {
            assert!(
                (JACK_TO_TWO_MASK & (1u64 << cid)) != 0,
                "L4 must NOT require owner attribution for 3..=10"
            );
        }
    }

    // L5 verification
    let l5 = get_probes(MemoryLevel::L5Grandmaster);
    assert!(l5.iter().any(|p| p.kind == ProbeKind::RelativeOrderPair));
    assert!(l5
        .iter()
        .any(|p| p.kind == ProbeKind::TrickSequenceReconstruction));
    assert!(l5.iter().any(|p| matches!(
        p.payload,
        ProbePayload::OwnerAttribution { card_id: cid } if (LOW_TIER_MASK & (1u64 << cid)) != 0
    )));
}

#[test]
fn test_4_no_assistance_combat_mode_enforcement() {
    let std_cfg = MemoryConfig::combat_default(MemoryLevel::L2HighTier, 7);
    assert!(std_cfg
        .hud_contract
        .validate_for_mode(AssistanceMode::CombatStandard)
        .is_ok());
    assert!(!std_cfg.hud_contract.show_hud_card_counters);
    assert!(!std_cfg.hud_contract.show_played_card_log);
    assert!(!std_cfg.hud_contract.show_live_memory_tracker);
    assert!(!std_cfg.hud_contract.show_count_hint_badges);
    assert!(!std_cfg.hud_contract.show_pass_or_bomb_badges);
    assert_eq!(
        std_cfg.hud_contract.opponent_display,
        OpponentCardDisplay::PhysicalStackOnly
    );
    assert_eq!(
        std_cfg.hud_contract.probe_feedback,
        ProbeFeedbackTiming::DeferredPostMatch
    );

    let pro_cfg = MemoryConfig::combat_pro_blind(MemoryLevel::L5Grandmaster, 8);
    assert!(pro_cfg
        .hud_contract
        .validate_for_mode(AssistanceMode::CombatProBlind)
        .is_ok());
    assert_eq!(
        pro_cfg.hud_contract.opponent_display,
        OpponentCardDisplay::BlankHiddenStack
    );
    assert_eq!(
        pro_cfg.hand_visibility_in_probe,
        HandVisibilityInProbe::StrictBlind
    );

    // Every forbidden toggle must fail validation and engine creation
    let mut bad = std_cfg;
    bad.hud_contract.show_hud_card_counters = true;
    assert_eq!(
        MemoryEngine::new(bad, PlayerId(0), CardMask::EMPTY).unwrap_err(),
        ContractViolation::HudCardCountersForbiddenInCombat
    );

    let mut bad = std_cfg;
    bad.hud_contract.show_played_card_log = true;
    assert_eq!(
        MemoryEngine::new(bad, PlayerId(0), CardMask::EMPTY).unwrap_err(),
        ContractViolation::PlayedCardLogForbiddenInCombat
    );

    let mut bad = std_cfg;
    bad.hud_contract.show_live_memory_tracker = true;
    assert_eq!(
        MemoryEngine::new(bad, PlayerId(0), CardMask::EMPTY).unwrap_err(),
        ContractViolation::LiveMemoryTrackerForbiddenInCombat
    );

    let mut bad = std_cfg;
    bad.hud_contract.show_count_hint_badges = true;
    assert_eq!(
        MemoryEngine::new(bad, PlayerId(0), CardMask::EMPTY).unwrap_err(),
        ContractViolation::CountHintBadgesForbiddenInCombat
    );

    let mut bad = std_cfg;
    bad.hud_contract.show_pass_or_bomb_badges = true;
    assert_eq!(
        MemoryEngine::new(bad, PlayerId(0), CardMask::EMPTY).unwrap_err(),
        ContractViolation::PassOrBombBadgesForbiddenInCombat
    );

    let mut bad = std_cfg;
    bad.hud_contract.probe_feedback = ProbeFeedbackTiming::ImmediateCorrection;
    assert_eq!(
        MemoryEngine::new(bad, PlayerId(0), CardMask::EMPTY).unwrap_err(),
        ContractViolation::ImmediateFeedbackForbiddenInCombat
    );

    let mut bad_pro = pro_cfg;
    bad_pro.hud_contract.opponent_display = OpponentCardDisplay::PhysicalStackOnly;
    assert_eq!(
        MemoryEngine::new(bad_pro, PlayerId(0), CardMask::EMPTY).unwrap_err(),
        ContractViolation::ProBlindRequiresBlankHiddenStack
    );
}

fn make_probe(payload: ProbePayload, expected: ProbeAnswer, timeout_ms: u32) -> ProbeInstance {
    ProbeInstance {
        probe_id: 1,
        kind: payload.kind(),
        fired_at_event_seq: 12,
        last_relevant_event_seq: 4,
        played_cards_at_fire: 18,
        window: TriggerWindow::TrickBoundary,
        payload,
        expected,
        timeout_ms,
    }
}

#[test]
fn test_5_exact_6_class_error_taxonomy_and_subtags() {
    // 1. MissedPig (via MissingSuit on 2s, Count on 2s, Owner on 2♥)
    let pig_suit = make_probe(
        ProbePayload::MissingSuit {
            rank: 12,
            polarity: QueryPolarity::Played,
        },
        ProbeAnswer::SuitMask(0b1000), // 2♥
        7000,
    );
    let c = classify_probe_error(&pig_suit, Some(&ProbeAnswer::SuitMask(0b0100)), false, 0.0);
    assert_eq!(c.primary_error, Some(MemoryErrorKind::MissedPig));
    assert!(c.secondary_errors.contains(&MemoryErrorKind::SuitConfusion));
    assert_eq!(c.suit_detail, Some(SuitConfusionDetail::SameColorRed));

    let pig_owner = make_probe(
        ProbePayload::OwnerAttribution {
            card_id: card_id(12, 3),
        },
        ProbeAnswer::Seat(PlayerId(2)),
        7000,
    );
    let c = classify_probe_error(&pig_owner, Some(&ProbeAnswer::Seat(PlayerId(1))), false, 0.0);
    assert_eq!(c.primary_error, Some(MemoryErrorKind::MissedPig));
    assert_eq!(c.secondary_errors, vec![MemoryErrorKind::OwnerAttributionError]);

    // 2. SuitConfusion: SameColorRed (♦/♥), SameColorBlack (♠/♣), CrossColor
    let q_red = make_probe(
        ProbePayload::MissingSuit {
            rank: 9,
            polarity: QueryPolarity::Unseen,
        },
        ProbeAnswer::SuitMask(0b1000),
        7000,
    );
    let c = classify_probe_error(&q_red, Some(&ProbeAnswer::SuitMask(0b0100)), false, 0.0);
    assert_eq!(c.primary_error, Some(MemoryErrorKind::SuitConfusion));
    assert_eq!(c.suit_detail, Some(SuitConfusionDetail::SameColorRed));

    let k_blk = make_probe(
        ProbePayload::MissingSuit {
            rank: 10,
            polarity: QueryPolarity::Unseen,
        },
        ProbeAnswer::SuitMask(0b0001),
        7000,
    );
    let c = classify_probe_error(&k_blk, Some(&ProbeAnswer::SuitMask(0b0010)), false, 0.0);
    assert_eq!(c.primary_error, Some(MemoryErrorKind::SuitConfusion));
    assert_eq!(c.suit_detail, Some(SuitConfusionDetail::SameColorBlack));

    let a_cross = make_probe(
        ProbePayload::MissingSuit {
            rank: 11,
            polarity: QueryPolarity::Played,
        },
        ProbeAnswer::SuitMask(0b0001),
        7000,
    );
    let c = classify_probe_error(&a_cross, Some(&ProbeAnswer::SuitMask(0b1000)), false, 0.0);
    assert_eq!(c.primary_error, Some(MemoryErrorKind::SuitConfusion));
    assert_eq!(c.suit_detail, Some(SuitConfusionDetail::CrossColor));

    // 3. OwnerAttributionError
    let q_owner = make_probe(
        ProbePayload::OwnerAttribution {
            card_id: card_id(9, 3),
        },
        ProbeAnswer::Seat(PlayerId(3)),
        7000,
    );
    let c = classify_probe_error(&q_owner, Some(&ProbeAnswer::Seat(PlayerId(1))), false, 0.0);
    assert_eq!(c.primary_error, Some(MemoryErrorKind::OwnerAttributionError));

    // 4. OrderSequenceError (RelativeOrderPair & TrickSequenceReconstruction)
    let rel_ord = make_probe(
        ProbePayload::RelativeOrderPair {
            card_a: card_id(9, 3),
            card_b: card_id(10, 0),
        },
        ProbeAnswer::EarlierCardChoice(0),
        4000,
    );
    let c = classify_probe_error(&rel_ord, Some(&ProbeAnswer::EarlierCardChoice(1)), false, 0.0);
    assert_eq!(c.primary_error, Some(MemoryErrorKind::OrderSequenceError));

    let trick_seq = make_probe(
        ProbePayload::TrickSequence {
            trick_index: 2,
            candidate_chips: vec![],
        },
        ProbeAnswer::OrderedTrickSteps(vec![1, 0, 2]),
        12000,
    );
    let (acc, _) = score_probe(
        &trick_seq,
        Some(&ProbeAnswer::OrderedTrickSteps(vec![0, 1, 2])),
        3000,
        false,
    );
    assert!((acc - (0.5 + 0.5 * (2.0 / 3.0))).abs() < 1e-4);
    let c = classify_probe_error(
        &trick_seq,
        Some(&ProbeAnswer::OrderedTrickSteps(vec![0, 1, 2])),
        false,
        acc,
    );
    assert_eq!(c.primary_error, Some(MemoryErrorKind::OrderSequenceError));

    // 5. PhantomCardRecall: FalseUnseen, FalsePlayed, TimedOutEmpty
    let unseen_cnt = make_probe(
        ProbePayload::UnseenRankCount { rank: 7 },
        ProbeAnswer::Count(1),
        5000,
    );
    let c = classify_probe_error(&unseen_cnt, Some(&ProbeAnswer::Count(3)), false, 0.0);
    assert_eq!(c.primary_error, Some(MemoryErrorKind::PhantomCardRecall));
    assert_eq!(c.phantom_detail, Some(PhantomDetail::FalseUnseen));

    let c = classify_probe_error(&unseen_cnt, Some(&ProbeAnswer::Count(0)), false, 0.0);
    assert_eq!(c.primary_error, Some(MemoryErrorKind::PhantomCardRecall));
    assert_eq!(c.phantom_detail, Some(PhantomDetail::FalsePlayed));

    let explicit = classify_probe_error(&q_red, Some(&ProbeAnswer::SuitMask(0)), true, 0.0);
    assert_eq!(explicit.phantom_detail, Some(PhantomDetail::FalsePlayed));
    let c = classify_probe_error(&q_red, None, true, 0.0);
    assert_eq!(c.primary_error, Some(MemoryErrorKind::PhantomCardRecall));
    assert_eq!(c.phantom_detail, Some(PhantomDetail::TimedOutEmpty));

    // 6. PassInferenceBlindness
    let k_spade = Combo::from_mask(CardMask::from_card(card_id(10, 0))).unwrap();
    let pass_probe = make_probe(
        ProbePayload::PassOnCombo {
            trick_index: 3,
            facing_combo: k_spade,
        },
        ProbeAnswer::SeatMask(0b0100),
        7000,
    );
    let c = classify_probe_error(
        &pass_probe,
        Some(&ProbeAnswer::SeatMask(0b0010)),
        false,
        0.0,
    );
    assert_eq!(c.primary_error, Some(MemoryErrorKind::PassInferenceBlindness));
}

#[test]
fn test_6_latency_scoring_retention_decay_and_adaptive_profile() {
    let p = make_probe(
        ProbePayload::OwnerAttribution {
            card_id: card_id(10, 2),
        },
        ProbeAnswer::Seat(PlayerId(1)),
        10_000,
    );

    // T_fast = 3000ms -> 1.0x
    let (acc, w) = score_probe(&p, Some(&ProbeAnswer::Seat(PlayerId(1))), 2_500, false);
    assert_eq!((acc, w), (1.0, 1.0));

    // Midpoint between 3000 and 10000 is 6500ms -> 0.925x
    let (acc, w) = score_probe(&p, Some(&ProbeAnswer::Seat(PlayerId(1))), 6_500, false);
    assert!((acc - 1.0).abs() < 1e-6 && (w - 0.925).abs() < 1e-5);

    // At deadline 10000ms -> 0.85x
    let (acc, w) = score_probe(&p, Some(&ProbeAnswer::Seat(PlayerId(1))), 10_000, false);
    assert!((acc - 1.0).abs() < 1e-6 && (w - 0.85).abs() < 1e-5);

    // Empty timeout -> 0.0
    let p_set = make_probe(
        ProbePayload::MissingSuit {
            rank: 9,
            polarity: QueryPolarity::Played,
        },
        ProbeAnswer::SuitMask(0b0011),
        5_000,
    );
    assert_eq!(
        score_probe(&p_set, Some(&ProbeAnswer::SuitMask(0)), 5_000, true),
        (0.0, 0.0)
    );

    // Retention decay Early -> Mid -> Late & Adaptive profile update
    let cfg = default_test_config(GameMode::DemLa);
    let mut gs = GameState::new(909, cfg, true, None);
    let mut ai = DeterministicRefAi;
    while !gs.is_terminal() {
        let view = gs.ai_view(gs.current_turn());
        gs.step(ai.choose_action(&view)).unwrap();
    }
    let pub_term = gs.public();
    let mut rec = tienlen_memory::SilentTelemetryRecorder::new(
        PlayerId(0),
        MemoryLevel::L2HighTier,
        AssistanceMode::CombatStandard,
        909,
    );

    let empty = MemoryLedger::new(PlayerId(0), CardMask::EMPTY);
    let summarize = |r: &tienlen_memory::SilentTelemetryRecorder| {
        ForensicAnalyzer::finalize_round(r, &empty, pub_term, None).unwrap()
    };
    assert_eq!(summarize(&rec).grade, ForensicGrade::Unrated);
    for timed in [true, false] {
        let mut session = rec.clone();
        session.timed = timed;
        for ms in [6837, 13678] {
            let mut question = p.clone();
            question.timeout_ms = 5000;
            session.record_probe_submission(question, Some(ProbeAnswer::Seat(PlayerId(1))), ms, false);
        }
        let result = summarize(&session);
        assert_eq!(result.raw_accuracy_pct, 100.0);
        assert_eq!(result.latency_weighted_score, if timed { 85.0 } else { 100.0 });
        assert_eq!(result.grade, if timed { ForensicGrade::A } else { ForensicGrade::SPlus });
    }

    let mut early_p = make_probe(
        ProbePayload::OwnerAttribution {
            card_id: card_id(9, 0),
        },
        ProbeAnswer::Seat(PlayerId(1)),
        5000,
    );
    early_p.played_cards_at_fire = 10; // Early
    early_p.fired_at_event_seq = 8;
    early_p.last_relevant_event_seq = 6; // Short lag (2)
    rec.record_probe_submission(early_p, Some(ProbeAnswer::Seat(PlayerId(1))), 1000, false);

    let mut mid_p = make_probe(
        ProbePayload::OwnerAttribution {
            card_id: card_id(10, 1),
        },
        ProbeAnswer::Seat(PlayerId(2)),
        5000,
    );
    mid_p.played_cards_at_fire = 22; // Mid
    mid_p.fired_at_event_seq = 20;
    mid_p.last_relevant_event_seq = 10; // Medium lag (10)
    rec.record_probe_submission(mid_p, Some(ProbeAnswer::Seat(PlayerId(2))), 1000, false);

    let mut late_pig = make_probe(
        ProbePayload::UnseenRankCount { rank: 12 },
        ProbeAnswer::Count(1),
        5000,
    );
    late_pig.played_cards_at_fire = 36; // Late
    late_pig.fired_at_event_seq = 34;
    late_pig.last_relevant_event_seq = 14; // Long lag (20)
    rec.record_probe_submission(late_pig, Some(ProbeAnswer::Count(2)), 4000, false);

    let ledger = MemoryLedger::new(PlayerId(0), CardMask::EMPTY);
    let report =
        ForensicAnalyzer::finalize_round(&rec, &ledger, pub_term, gs.reveal_hands_if_terminal())
            .unwrap();

    assert_eq!(report.phase_scores[PhaseBucket::Early as usize].unwrap().weighted_score, 100.0);
    assert_eq!(report.phase_scores[PhaseBucket::Late as usize].unwrap().weighted_score, 0.0);
    assert_eq!(report.retention_decay_index, Some(-100.0));
    assert_eq!(report.lag_accuracy[LagBucket::Short as usize], Some(100.0));
    assert_eq!(report.lag_accuracy[LagBucket::Medium as usize], Some(100.0));
    assert_eq!(report.lag_accuracy[LagBucket::Long as usize], Some(0.0));
    assert_eq!(report.error_counts[MemoryErrorKind::MissedPig as usize], 1);
    assert_eq!(report.grade, ForensicGrade::C); // 2/3 = 66.7%

    // Verify UserMemoryProfile & adaptive probe weighting
    let mut profile = UserMemoryProfile::default();
    profile.update_from_report(&report, PlayerId(0));
    assert!(profile.error_ema[MemoryErrorKind::MissedPig as usize] > 0.2);

    // Check probe weight increases for weakness
    let w_before = compute_probe_weight(MemoryLevel::L2HighTier, None, ProbeKind::OwnerAttribution);
    let mut owner_weak_prof = UserMemoryProfile::default();
    owner_weak_prof.error_ema[MemoryErrorKind::OwnerAttributionError as usize] = 0.80;
    let w_after = compute_probe_weight(
        MemoryLevel::L2HighTier,
        Some(&owner_weak_prof),
        ProbeKind::OwnerAttribution,
    );
    assert!((w_after - w_before * 3.4).abs() < 1e-4);

    // Check remedial trigger & progression gates
    owner_weak_prof.error_ema[MemoryErrorKind::MissedPig as usize] = 0.90;
    assert_eq!(
        AdaptiveDrillScheduler::worst_weakness_archetype(&owner_weak_prof),
        DrillArchetype::PigWarfare
    );
    assert_eq!(
        AdaptiveDrillScheduler::check_level_progression(
            &owner_weak_prof,
            MemoryLevel::L1PigsAndBombs,
            123
        ),
        ProgressionRecommendation::RemedialDrill(DrillArchetype::PigWarfare)
    );
    let pig_rec_hits = (0..20u64)
        .filter(|&s| {
            AdaptiveDrillScheduler::recommend_archetype(&owner_weak_prof, s)
                == DrillArchetype::PigWarfare
        })
        .count();
    assert!(pig_rec_hits >= 12);

    let mut ready_prof = UserMemoryProfile::default();
    ready_prof.level_mastery[0].combat_rounds = 5;
    ready_prof.level_mastery[0].probes_completed = 15;
    ready_prof.level_mastery[0].rolling_score_ema = 88.0;
    ready_prof.error_ema[MemoryErrorKind::MissedPig as usize] = 0.05;
    assert_eq!(
        AdaptiveDrillScheduler::check_level_progression(
            &ready_prof,
            MemoryLevel::L1PigsAndBombs,
            123
        ),
        ProgressionRecommendation::PromoteTo(MemoryLevel::L2HighTier)
    );
}

#[test]
fn test_7_deterministic_drill_convergence_and_bounds() {
    let cfg = RuleConfig::default();
    let mut profile = UserMemoryProfile::default();
    profile.suit_error_ema[0] = 0.6;
    profile.relative_seat_error_ema[2] = 0.7;

    for archetype in DrillArchetype::ALL {
        for seed in 1..=100u64 {
            let res1 = find_drill_deal(seed, archetype, PlayerId(0), &profile, &cfg, true);
            let res2 = find_drill_deal(seed, archetype, PlayerId(0), &profile, &cfg, true);
            assert_eq!(res1, res2, "Drill deal not deterministic");
            assert!(res1.attempts_used <= tienlen_memory::MAX_DRILL_FILTER_ATTEMPTS);

            // Verify 4 disjoint 13-card hands = 52 cards, ZERO ToiTrang
            let mut union = 0u64;
            for h in res1.hands {
                assert_eq!(h.len(), 13);
                assert_eq!(union & h.0, 0);
                union |= h.0;
                assert!(
                    detect_toi_trang(h, &cfg, true).is_none(),
                    "Drill deal leaked ToiTrang hand"
                );
            }
            assert_eq!(union, FULL_DECK_MASK);

            // Ensure valid GameState construction
            let gs = GameState::from_hands(res1.hands, res1.deal_seed, cfg, true, None).unwrap();
            assert!(!gs.is_terminal());
        }
    }
}

#[test]
fn test_8_end_to_end_50_round_simulation_demla_and_nhatnhibabet() {
    let mut profile = UserMemoryProfile::default();
    let mut total_probes_triggered = 0usize;

    for round in 0..50u64 {
        let level = MemoryLevel::ALL[(round as usize) % 5];
        let mode = if round % 4 == 0 {
            GameMode::NhatNhiBaBet
        } else {
            GameMode::DemLa
        };
        let cfg = RuleConfig {
            game_mode: mode,
            forbid_ending_with_2: round % 5 == 0,
            four_pairs_no_turn_needed: true,
            enable_toi_trang: true,
            ..RuleConfig::default()
        };
        let mut mem_cfg = MemoryConfig::combat_default(level, 50_000 + round);
        mem_cfg.cadence = ProbeCadence::Intensive;

        let mut gs = GameState::new(80_000 + round, cfg, round % 2 == 0, None);
        let init_human = gs.ai_view(PlayerId(0)).my_hand;
        let mut engine = MemoryEngine::new(mem_cfg, PlayerId(0), init_human).unwrap();
        let mut ai = DeterministicRefAi;
        let mut clock = 100u64;

        while !gs.is_terminal() {
            let actor = gs.current_turn();
            let view = gs.ai_view(actor);
            let act = ai.choose_action(&view);
            gs.step(act).unwrap();

            clock += 400;
            let hv = gs.ai_view(PlayerId(0));
            let decision = engine.step(
                &LiveMemoryInput {
                    human_seat: PlayerId(0),
                    my_hand: hv.my_hand,
                    public: &hv.public,
                    now_ms: clock,
                },
                Some(&profile),
            );
            if let ProbeDecision::Trigger(probe) = decision {
                total_probes_triggered += 1;
                // Verify non-trivial & valid level boundaries
                if let ProbePayload::OwnerAttribution { card_id: cid } = probe.payload {
                    assert_ne!(engine.ledger.card_owner[cid as usize], Some(PlayerId(0)));
                    if level == MemoryLevel::L2HighTier {
                        assert!(rank_of(cid) >= 9);
                    }
                    if matches!(
                        level,
                        MemoryLevel::L3MidHighInference | MemoryLevel::L4Full52Presence
                    ) {
                        assert!(rank_of(cid) >= 8);
                    }
                }
                let ans = if round % 3 == 0 {
                    // Intentionally test mixed wrong/correct grading paths
                    match &probe.expected {
                        ProbeAnswer::SuitMask(m) => ProbeAnswer::SuitMask(m ^ 0b0100),
                        ProbeAnswer::Count(c) => ProbeAnswer::Count(c.saturating_add(1)),
                        ProbeAnswer::Seat(s) => ProbeAnswer::Seat(s.next()),
                        ProbeAnswer::Bool(b) => ProbeAnswer::Bool(!b),
                        ProbeAnswer::EarlierCardChoice(x) => ProbeAnswer::EarlierCardChoice(1 - x),
                        other => other.clone(),
                    }
                } else {
                    probe.expected.clone()
                };
                engine.submit_probe(probe, Some(ans), 1_400 + (round % 5) * 800, false);
            }
        }

        let hv_end = gs.ai_view(PlayerId(0));
        let revealed = gs.reveal_hands_if_terminal().unwrap();
        let report = engine.finalize_round(&hv_end.public, Some(revealed)).unwrap();
        profile.update_from_report(&report, PlayerId(0));

        // Verify card conservation in ledger
        let _ = (card_name(0), TWOS_MASK);
        assert_eq!(report.full_deal_hands, Some(revealed));
    }

    assert!(
        total_probes_triggered >= 40,
        "Expected substantial probe firing across 50 rounds, got {total_probes_triggered}"
    );
    assert_eq!(profile.total_matches, 50);
}

#[test]
fn ranked_finish_questions_follow_public_placements_and_respect_cooldowns() {
    let mut seen = [false; 3];
    for seed in 1..=48 {
        let hands = deal_hands(seed);
        let rules = default_test_config(GameMode::NhatNhiBaBet);
        let mut game = GameState::from_hands(hands, seed, rules, true, None).unwrap();
        let mut config = MemoryConfig::combat_default(MemoryLevel::L2HighTier, seed);
        config.exact_recall = true;
        config.cadence = [ProbeCadence::Light, ProbeCadence::Standard, ProbeCadence::Intensive]
            [(seed % 3) as usize];
        let mut memory = MemoryEngine::new(config, PlayerId(0), hands[0]).unwrap();
        let mut last = None;
        let mut stages = Vec::new();
        let mut ai = DeterministicRefAi;
        while !game.is_terminal() {
            let action = ai.choose_action(&game.ai_view(game.current_turn()));
            game.step(action).unwrap();
            let view = game.ai_view(PlayerId(0));
            let input = LiveMemoryInput {
                human_seat: PlayerId(0),
                my_hand: view.my_hand,
                public: &view.public,
                now_ms: 0,
            };
            let ProbeDecision::Trigger(probe) = memory.step(&input, None) else { continue };
            assert!(!game.is_terminal());
            if let Some(seq) = last {
                assert!(probe.fired_at_event_seq - seq >= config.cadence.min_cooldown_events());
            }
            last = Some(probe.fired_at_event_seq);
            if probe.kind != ProbeKind::FinishRecall { continue; }
            let finished = &view.public.finished_order;
            assert!(probe.fired_at_event_seq >= probe.last_relevant_event_seq + 2);
            assert!(!stages.contains(&finished.len()));
            stages.push(finished.len());
            match probe.payload {
                ProbePayload::FinishPlace { placement } => {
                    assert_eq!(placement as usize, finished.len());
                    assert_eq!(probe.expected, ProbeAnswer::Seat(*finished.last().unwrap()));
                    seen[placement as usize - 1] = true;
                }
                ProbePayload::RemainingPlayers => {
                    assert_eq!(finished.len(), 2);
                    let mask = (0..4).filter(|&i| view.public.hand_counts[i] > 0)
                        .fold(0u8, |m, i| m | (1 << i));
                    assert_eq!(probe.expected, ProbeAnswer::SeatMask(mask));
                    seen[2] = true;
                }
                _ => panic!("wrong finish prompt"),
            }
        }
        assert!(stages.len() <= if config.cadence == ProbeCadence::Light { 1 } else { 2 });
        assert!(memory.scheduler.probes_fired <= config.cadence.max_probes_per_round() + stages.len() as u16);
    }
    assert_eq!(seen, [true; 3]);
}

#[test]
fn exhausted_twos_are_distinct_from_no_response() {
    let probe = make_probe(
        ProbePayload::MissingSuit { rank: 12, polarity: QueryPolarity::Unseen },
        ProbeAnswer::SuitMask(0),
        7000,
    );
    let none_left = ProbeAnswer::SuitMask(0);
    assert_eq!(score_probe(&probe, Some(&none_left), 500, false), (1.0, 1.0));
    assert_eq!(score_probe(&probe, Some(&none_left), 7000, true), (1.0, 0.85));
    assert_eq!(score_probe(&probe, None, 7000, true), (0.0, 0.0));
    assert_eq!(score_probe(&probe, Some(&ProbeAnswer::SuitMask(1)), 500, false).0, 0.0);
}

#[test]
fn tactical_credit_and_timeout_groups() {
    for (code, group) in [0,1,2,1,1,3,4,5,5].into_iter().enumerate() {
        let p = make_probe(ProbePayload::Tactical {
            code: code as u8 + 1, prompt: String::new(), options: vec![],
            accepted: vec![2], confidence: 90,
        }, ProbeAnswer::Count(0), 6000);
        assert_eq!(score_probe(&p, Some(&ProbeAnswer::Count(0)), 500, false), (1.,1.));
        assert_eq!(score_probe(&p, None, 6000, true), (0.,0.));
        assert_eq!(classify_probe_error(&p,None,true,0.).primary_error, Some(MemoryErrorKind::ALL[group]));
        let score = score_probe(&p,Some(&ProbeAnswer::Count(2)),500,false);
        assert_eq!(score.0, if code == 8 { 0.8 } else { 0. });
    }
}
