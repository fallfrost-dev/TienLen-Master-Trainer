use tienlen_core::{
    card_id, deal_hands, rank_of, Action, CardMask, Combo, GameState, PlayerId, PublicEvent,
    PublicPhase, RuleConfig, FULL_DECK_MASK,
};
use tienlen_memory::{
    classify_probe_error, find_drill_deal, score_probe, AdaptiveDrillScheduler, AssistanceMode,
    CombatHudContract, ContractViolation, DrillArchetype, ForensicError, HandVisibilityInProbe,
    LiveMemoryInput, MemoryConfig, MemoryEngine, MemoryErrorKind, MemoryLedger, MemoryLevel,
    OpponentCardDisplay, PhantomDetail, ProbeAnswer, ProbeCadence, ProbeDecision,
    ProbeFeedbackTiming, ProbeInstance, ProbePayload, ProbeScheduler, ProgressionRecommendation,
    QueryPolarity, SuitConfusionDetail, TriggerWindow, UserMemoryProfile, HIGH_TIER_MASK,
    JACK_TO_TWO_MASK, LOW_TIER_MASK, MID_HIGH_MASK,
};

fn cards(names: &[&str]) -> CardMask {
    let mut m = 0u64;
    for &s in names {
        let id = tienlen_core::parse_card_name(s).unwrap_or_else(|| panic!("bad card {s}"));
        m |= 1u64 << id;
    }
    CardMask(m)
}

fn combo(names: &[&str]) -> Combo {
    Combo::from_mask(cards(names)).unwrap_or_else(|| panic!("bad combo {names:?}"))
}

fn make_probe(payload: ProbePayload, expected: ProbeAnswer, timeout_ms: u32) -> ProbeInstance {
    ProbeInstance {
        probe_id: 1,
        kind: payload.kind(),
        fired_at_event_seq: 18,
        last_relevant_event_seq: 8,
        played_cards_at_fire: 20,
        window: TriggerWindow::TrickBoundary,
        payload,
        expected,
        timeout_ms,
    }
}

#[test]
fn qa_mem_non_terminal_finalize_rejected_in_playing_and_cut_window() {
    let mut cfg = RuleConfig::default();
    cfg.must_play_3_spades_first_game = false;
    cfg.enable_toi_trang = false;

    // Construct a state that enters PublicPhase::CutWindow (only P1 holds 4-Pairs)
    let hands = [
        cards(&["K♠", "3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "3♣", "5♣", "7♣", "3♥", "4♥", "5♥"]),
        cards(&["9♠", "9♣", "10♠", "10♣", "J♠", "J♣", "Q♠", "Q♣", "3♦", "4♦", "5♦", "6♦", "7♦"]),
        cards(&["2♠", "8♦", "9♦", "10♦", "J♦", "Q♦", "K♦", "A♦", "8♣", "4♣", "6♣", "6♥", "8♥"]),
        cards(&["7♥", "2♦", "9♥", "10♥", "J♥", "Q♥", "K♣", "K♥", "A♣", "A♥", "A♠", "2♣", "2♥"]),
    ];
    let mut gs = GameState::from_hands(hands, 1, cfg, false, Some(PlayerId(0))).unwrap();
    let mut mem = MemoryEngine::new(
        MemoryConfig::combat_default(MemoryLevel::L5Grandmaster, 42),
        PlayerId(0),
        hands[0],
    )
    .unwrap();

    // Playing phase -> finalize_round MUST reject even if caller synthesizes fake hands
    gs.step(Action::Play(combo(&["K♠"]))).unwrap();
    let hv_play = gs.ai_view(PlayerId(0));
    mem.step(
        &LiveMemoryInput {
            human_seat: PlayerId(0),
            my_hand: hv_play.my_hand,
            public: &hv_play.public,
            now_ms: 1000,
        },
        None,
    );
    assert_eq!(gs.phase(), PublicPhase::Playing);
    assert_eq!(
        mem.finalize_round(&hv_play.public, Some(hands)),
        Err(ForensicError::GameNotTerminal)
    );

    // Advance to CutWindow (P1 has 4-Pairs 9..Q)
    gs.step(Action::Pass).unwrap(); // P1 passes
    gs.step(Action::Play(combo(&["2♠"]))).unwrap();
    gs.step(Action::Pass).unwrap(); // P3 passes
    gs.step(Action::Pass).unwrap(); // P0 passes -> CutWindow for P1!
    assert_eq!(gs.phase(), PublicPhase::CutWindow);
    assert_eq!(gs.current_turn(), PlayerId(1));

    // Even using gs.public() directly during CutWindow (and for candidate P1's AiView), finalize_round MUST reject!
    let hv_cand = gs.ai_view(PlayerId(1));
    assert_eq!(hv_cand.public.phase, PublicPhase::CutWindow);
    assert_eq!(
        mem.finalize_round(&hv_cand.public, Some(hands)),
        Err(ForensicError::GameNotTerminal)
    );
    assert_eq!(
        mem.finalize_round(gs.public(), Some(hands)),
        Err(ForensicError::GameNotTerminal)
    );

    // P0 (non-candidate) AiView during CutWindow must keep MemoryEngine identical if P1 declines
    let hv_p0_cw = gs.ai_view(PlayerId(0));
    assert_eq!(hv_p0_cw.public.phase, PublicPhase::Playing);
    let _ = mem.step(
        &LiveMemoryInput {
            human_seat: PlayerId(0),
            my_hand: hv_p0_cw.my_hand,
            public: &hv_p0_cw.public,
            now_ms: 2000,
        },
        None,
    );
    let ledger_before_decline = mem.ledger.clone();
    gs.step(Action::DeclineCutWindow).unwrap();
    // Only TrickWon event was added (zero DeclineCutWindow leakage)
    assert_eq!(gs.phase(), PublicPhase::Playing);
    assert!(matches!(
        gs.public().event_history.last(),
        Some(PublicEvent::TrickWon { .. })
    ));
    assert_eq!(ledger_before_decline.pass_records.len(), 3);
}

#[test]
fn qa_mem_all_5_levels_masks_and_exact_probe_boundaries() {
    // Verify exact level masks against MEMORY_TRAINING_SPEC.md §2.1 & §2.2
    let l1 = MemoryLevel::L1PigsAndBombs.focus_spec();
    assert_eq!(l1.presence_mask.len(), 4);
    assert_eq!(l1.exact_suit_mask.len(), 4);
    assert_eq!(l1.owner_attribution_mask, CardMask::EMPTY);
    assert!(!l1.enables_dead_card_inference);
    assert!(!l1.enables_pass_inference);
    assert!(!l1.enables_sequence_reconstruction);

    let l2 = MemoryLevel::L2HighTier.focus_spec();
    assert_eq!(l2.presence_mask, CardMask(HIGH_TIER_MASK));
    assert_eq!(l2.presence_mask.len(), 16);
    assert_eq!(l2.exact_suit_mask, CardMask(HIGH_TIER_MASK));
    assert_eq!(l2.owner_attribution_mask, CardMask(HIGH_TIER_MASK));

    let l3 = MemoryLevel::L3MidHighInference.focus_spec();
    assert_eq!(l3.presence_mask, CardMask(MID_HIGH_MASK));
    assert_eq!(l3.presence_mask.len(), 28);
    assert_eq!(l3.exact_suit_mask, CardMask(JACK_TO_TWO_MASK));
    assert_eq!(l3.exact_suit_mask.len(), 20);
    assert_eq!(l3.owner_attribution_mask, CardMask(JACK_TO_TWO_MASK));
    assert!(l3.enables_dead_card_inference);
    assert!(l3.enables_pass_inference);
    assert!(!l3.enables_sequence_reconstruction);

    let l4 = MemoryLevel::L4Full52Presence.focus_spec();
    assert_eq!(l4.presence_mask, CardMask(FULL_DECK_MASK));
    assert_eq!(l4.exact_suit_mask, CardMask(FULL_DECK_MASK));
    assert_eq!(l4.owner_attribution_mask, CardMask(JACK_TO_TWO_MASK));
    assert!(l4.enables_dead_card_inference);
    assert!(l4.enables_pass_inference);
    assert!(!l4.enables_sequence_reconstruction);

    let l5 = MemoryLevel::L5Grandmaster.focus_spec();
    assert_eq!(l5.presence_mask, CardMask(FULL_DECK_MASK));
    assert_eq!(l5.exact_suit_mask, CardMask(FULL_DECK_MASK));
    assert_eq!(l5.owner_attribution_mask, CardMask(FULL_DECK_MASK));
    assert!(l5.enables_dead_card_inference);
    assert!(l5.enables_pass_inference);
    assert!(l5.enables_sequence_reconstruction);
    assert_eq!(LOW_TIER_MASK.count_ones(), 24);

    // Build a game containing plays of 3..8, 9, 10, J, Q, K, A, 2 + Bomb + Passes + Closed tricks
    let mut cfg = RuleConfig::default();
    cfg.must_play_3_spades_first_game = false;
    cfg.enable_toi_trang = false;
    let hands = [
        cards(&["3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠", "2♠"]),
        cards(&["3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "10♣", "J♣", "Q♣", "K♣", "A♣", "2♣"]),
        cards(&["3♦", "3♥", "4♦", "4♥", "5♦", "5♥", "9♦", "10♦", "J♦", "Q♦", "K♦", "A♦", "2♦"]),
        cards(&["6♦", "6♥", "7♦", "7♥", "8♦", "8♥", "9♥", "10♥", "J♥", "Q♥", "K♥", "A♥", "2♥"]),
    ];
    let mut gs = GameState::from_hands(hands, 1, cfg, false, Some(PlayerId(1))).unwrap();

    // Trick 0: P1 plays 9♣ -> P2 plays 10♦ -> P3 plays J♥ -> P0 passes -> P1 plays 2♣ -> P2 passes -> P3 plays 2♥ -> P1 passes (P0 & P2 already passed) -> TrickWon(P3)
    gs.step(Action::Play(combo(&["9♣"]))).unwrap();
    gs.step(Action::Play(combo(&["10♦"]))).unwrap();
    gs.step(Action::Play(combo(&["J♥"]))).unwrap();
    gs.step(Action::Pass).unwrap(); // P0 pass
    gs.step(Action::Play(combo(&["2♣"]))).unwrap();
    gs.step(Action::Pass).unwrap(); // P2 pass
    gs.step(Action::Play(combo(&["2♥"]))).unwrap();
    gs.step(Action::Pass).unwrap(); // P1 pass -> TrickWon(P3)

    // Trick 1: P3 leads 6♦ -> P0 passes -> P1 plays Q♣ -> P2 passes -> P3 passes -> TrickWon(P1)
    gs.step(Action::Play(combo(&["6♦"]))).unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Play(combo(&["Q♣"]))).unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Pass).unwrap();

    // Trick 2: P1 leads 3♣ -> P2 plays 2♦ -> P3 passes -> P0 passes -> P1 passes -> TrickWon(P2)
    gs.step(Action::Play(combo(&["3♣"]))).unwrap();
    gs.step(Action::Play(combo(&["2♦"]))).unwrap();
    gs.step(Action::Pass).unwrap(); // P3 pass
    gs.step(Action::Pass).unwrap(); // P0 pass
    gs.step(Action::Pass).unwrap(); // P1 pass -> TrickWon(P2)

    // Trick 3: P2 leads 3♦3♥-4♦4♥-5♦5♥ (3-Pairs) -> P3 passes -> P0 passes -> P1 passes
    gs.step(Action::Play(combo(&["3♦", "3♥", "4♦", "4♥", "5♦", "5♥"])))
        .unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Pass).unwrap();

    let v0 = gs.ai_view(PlayerId(0));
    let mut ledger = MemoryLedger::new(PlayerId(0), v0.my_hand);
    ledger.sync(&LiveMemoryInput {
        human_seat: PlayerId(0),
        my_hand: v0.my_hand,
        public: &v0.public,
        now_ms: 9999,
    });

    let probes_for = |lvl: MemoryLevel| -> Vec<ProbeInstance> {
        let sched = ProbeScheduler::new(MemoryConfig { exact_recall: true, ..MemoryConfig::combat_default(lvl, 123) });
        sched
            .build_eligible_probes(&ledger, &v0.public, TriggerWindow::TrickBoundary, None)
            .into_iter()
            .map(|(p, _)| p)
            .collect()
    };

    // L3: UnseenRankCount covers 9(6) and 10(7); MissingSuit & OwnerAttribution NEVER touch 9(6) or 10(7) or 3..8;
    // DeadCardInference NEVER starts below rank 6 (9).
    let l3_probes = probes_for(MemoryLevel::L3MidHighInference);
    assert!(l3_probes.iter().any(|p| matches!(
        p.payload,
        ProbePayload::UnseenRankCount { rank } if rank == 6 || rank == 7
    )));
    for p in &l3_probes {
        match p.payload {
            ProbePayload::MissingSuit { rank, .. } => assert!(rank >= 8),
            ProbePayload::OwnerAttribution { card_id: cid } => assert!(rank_of(cid) >= 8),
            ProbePayload::DeadCardQuad { rank } => assert!(rank >= 6),
            ProbePayload::DeadCardStraight { start_rank, .. } => assert!(start_rank >= 6),
            ProbePayload::DeadCardConsecutivePairs { start_rank, .. } => assert!(start_rank >= 6),
            _ => {}
        }
    }

    // L5: RelativeOrderPair never picks two cards with equal event_seq, never picks human's cards;
    // TrickSequenceReconstruction expected_order maps candidate_chips strictly to chronological steps.
    let l5_probes = probes_for(MemoryLevel::L5Grandmaster);
    for p in &l5_probes {
        if let ProbePayload::RelativeOrderPair { card_a, card_b } = p.payload {
            let sa = ledger.card_played_seq[card_a as usize].unwrap();
            let sb = ledger.card_played_seq[card_b as usize].unwrap();
            assert_ne!(sa, sb);
            assert_ne!(ledger.card_owner[card_a as usize], Some(PlayerId(0)));
            assert_ne!(ledger.card_owner[card_b as usize], Some(PlayerId(0)));
            let expected = if sa < sb { 0 } else { 1 };
            assert_eq!(p.expected, ProbeAnswer::EarlierCardChoice(expected));
        }
        if let ProbePayload::TrickSequence {
            trick_index,
            ref candidate_chips,
        } = p.payload
        {
            let ProbeAnswer::OrderedTrickSteps(ref order) = p.expected else {
                panic!("expected OrderedTrickSteps");
            };
            let reconstructed: Vec<_> = order.iter().map(|&idx| candidate_chips[idx as usize]).collect();
            assert_eq!(reconstructed, ledger.tricks[trick_index as usize].steps);
        }
    }
}

#[test]
fn qa_mem_scheduler_guardrails_and_no_finish_interruption() {
    let mut cfg = RuleConfig::default();
    cfg.must_play_3_spades_first_game = false;
    cfg.enable_toi_trang = false;
    let hands = deal_hands(777);
    let mut gs = GameState::from_hands(hands, 777, cfg, false, Some(PlayerId(0))).unwrap();

    for cadence in [ProbeCadence::Light, ProbeCadence::Standard, ProbeCadence::Intensive] {
        let mut mem_cfg = MemoryConfig::combat_default(MemoryLevel::L5Grandmaster, 888);
        mem_cfg.cadence = cadence;
        let mut eng = MemoryEngine::new(mem_cfg, PlayerId(0), hands[0]).unwrap();
        let mut g = gs.clone();
        let mut last_seq: Option<u32> = None;
        let mut count = 0u16;
        let mut clock = 0u64;

        while !g.is_terminal() {
            let v = g.ai_view(g.current_turn());
            let act = v.legal_actions[0];
            g.step(act).unwrap();
            clock += 250;
            let hv = g.ai_view(PlayerId(0));
            if let ProbeDecision::Trigger(p) = eng.step(
                &LiveMemoryInput {
                    human_seat: PlayerId(0),
                    my_hand: hv.my_hand,
                    public: &hv.public,
                    now_ms: clock,
                },
                None,
            ) {
                assert!(p.fired_at_event_seq >= cadence.min_events_from_start());
                if let Some(prev) = last_seq {
                    assert!(p.fired_at_event_seq - prev >= cadence.min_cooldown_events());
                }
                assert!(!matches!(
                    hv.public.event_history.last(),
                    Some(PublicEvent::PlayerFinished { .. } | PublicEvent::ToiTrangWon { .. })
                ));
                last_seq = Some(p.fired_at_event_seq);
                count += 1;
                eng.submit_probe(p.clone(), Some(p.expected.clone()), 1000, false);
            }
        }
        assert!(count <= cadence.max_probes_per_round());
    }

    // Explicitly verify PlayerFinished does NOT fire even if cooldown and load are maximally primed
    let mut mem_cfg = MemoryConfig::combat_default(MemoryLevel::L5Grandmaster, 1);
    mem_cfg.cadence = ProbeCadence::Intensive;
    let mut sched = ProbeScheduler::new(mem_cfg);
    while !gs.is_terminal() {
        let v = gs.ai_view(gs.current_turn());
        gs.step(v.legal_actions[0]).unwrap();
        if matches!(
            gs.public().event_history.last(),
            Some(PublicEvent::PlayerFinished { .. })
        ) {
            let hv = gs.ai_view(PlayerId(0));
            let mut ledger = MemoryLedger::new(PlayerId(0), hv.my_hand);
            ledger.sync(&LiveMemoryInput {
                human_seat: PlayerId(0),
                my_hand: hv.my_hand,
                public: &hv.public,
                now_ms: 5000,
            });
            assert_eq!(
                sched.evaluate(&ledger, &hv.public, 1, None),
                ProbeDecision::None
            );
            break;
        }
    }
}

#[test]
fn qa_mem_hud_contracts_and_6_class_error_edge_cases() {
    // 1. DrillFocused rejects HUD counters/logs/tracker while allowing ImmediateCorrection
    let drill_cfg = MemoryConfig::drill_default(MemoryLevel::L3MidHighInference, 9);
    assert!(drill_cfg
        .hud_contract
        .validate_for_mode(AssistanceMode::DrillFocused)
        .is_ok());

    let mut bad_drill = drill_cfg;
    bad_drill.hud_contract.show_hud_card_counters = true;
    assert_eq!(
        MemoryEngine::new(bad_drill, PlayerId(0), CardMask::EMPTY).unwrap_err(),
        ContractViolation::HudCardCountersForbiddenInCombat
    );

    let mut bad_drill_log = drill_cfg;
    bad_drill_log.hud_contract.show_played_card_log = true;
    assert_eq!(
        MemoryEngine::new(bad_drill_log, PlayerId(0), CardMask::EMPTY).unwrap_err(),
        ContractViolation::PlayedCardLogForbiddenInCombat
    );

    let mut bad_drill_tr = drill_cfg;
    bad_drill_tr.hud_contract.show_live_memory_tracker = true;
    assert_eq!(
        MemoryEngine::new(bad_drill_tr, PlayerId(0), CardMask::EMPTY).unwrap_err(),
        ContractViolation::LiveMemoryTrackerForbiddenInCombat
    );

    // ProBlind valid contract vs invalid non-blank stack
    let pro_contract = CombatHudContract::for_mode(AssistanceMode::CombatProBlind);
    assert_eq!(pro_contract.opponent_display, OpponentCardDisplay::BlankHiddenStack);
    assert_eq!(pro_contract.probe_feedback, ProbeFeedbackTiming::DeferredPostMatch);
    assert_eq!(
        MemoryConfig::combat_pro_blind(MemoryLevel::L5Grandmaster, 1).hand_visibility_in_probe,
        HandVisibilityInProbe::StrictBlind
    );

    // 2. Advanced 6-class error edge cases:
    // (a) MissingSuit Unseen vs Played FalseUnseen/FalsePlayed polarity semantics
    let p_unseen = make_probe(
        ProbePayload::MissingSuit {
            rank: 8,
            polarity: QueryPolarity::Unseen,
        },
        ProbeAnswer::SuitMask(0b0100), // J♦ truly unseen
        7000,
    );
    // Answered J♦ + J♥ unseen -> hallucinated J♥ (actually played) is unseen => FalseUnseen
    let c = classify_probe_error(&p_unseen, Some(&ProbeAnswer::SuitMask(0b1100)), false, 0.5);
    assert_eq!(c.primary_error, Some(MemoryErrorKind::PhantomCardRecall));
    assert_eq!(c.phantom_detail, Some(PhantomDetail::FalseUnseen));
    // Answered 0 unseen -> missed J♦ (hallucinated J♦ was played) => FalsePlayed
    let c = classify_probe_error(&p_unseen, Some(&ProbeAnswer::SuitMask(0b0000)), false, 0.0);
    assert_eq!(c.primary_error, Some(MemoryErrorKind::PhantomCardRecall));
    assert_eq!(c.phantom_detail, Some(PhantomDetail::FalsePlayed));

    // (b) CardPresenceSet: red ♦<->♥ swap vs Pig priority override
    let p_set_red = make_probe(
        ProbePayload::CardPresenceSet {
            cards: [card_id(9, 2), card_id(9, 3), card_id(4, 0), card_id(5, 1)], // Q♦, Q♥, 7♠, 8♣
        },
        ProbeAnswer::SubsetMask(0b0001), // Q♦ played
        7000,
    );
    let c = classify_probe_error(&p_set_red, Some(&ProbeAnswer::SubsetMask(0b0010)), false, 0.0); // answered Q♥
    assert_eq!(c.primary_error, Some(MemoryErrorKind::SuitConfusion));
    assert_eq!(c.suit_detail, Some(SuitConfusionDetail::SameColorRed));

    let p_set_pig = make_probe(
        ProbePayload::CardPresenceSet {
            cards: [card_id(12, 0), card_id(12, 1), card_id(4, 2), card_id(5, 3)], // 2♠, 2♣, 7♦, 8♥
        },
        ProbeAnswer::SubsetMask(0b0001), // 2♠ played
        7000,
    );
    let c = classify_probe_error(&p_set_pig, Some(&ProbeAnswer::SubsetMask(0b0010)), false, 0.0); // answered 2♣
    assert_eq!(c.primary_error, Some(MemoryErrorKind::MissedPig));
    assert!(c.secondary_errors.contains(&MemoryErrorKind::SuitConfusion));
    assert_eq!(c.suit_detail, Some(SuitConfusionDetail::SameColorBlack));

    // (c) BombHistory: wrong seat -> OwnerAttributionError; wrong mask & seat -> PhantomCardRecall + OwnerAttributionError
    let p_bomb = make_probe(
        ProbePayload::BombHistory {
            ask_cutter_seat: true,
        },
        ProbeAnswer::BombMaskAndSeat {
            bomb_kinds_mask: 0b010,
            cutter_seat: Some(PlayerId(2)),
        },
        7000,
    );
    let c = classify_probe_error(
        &p_bomb,
        Some(&ProbeAnswer::BombMaskAndSeat {
            bomb_kinds_mask: 0b010,
            cutter_seat: Some(PlayerId(3)),
        }),
        false,
        0.5,
    );
    assert_eq!(c.primary_error, Some(MemoryErrorKind::OwnerAttributionError));

    let c = classify_probe_error(
        &p_bomb,
        Some(&ProbeAnswer::BombMaskAndSeat {
            bomb_kinds_mask: 0b000,
            cutter_seat: Some(PlayerId(3)),
        }),
        false,
        0.0,
    );
    assert_eq!(c.primary_error, Some(MemoryErrorKind::PhantomCardRecall));
    assert!(c.secondary_errors.contains(&MemoryErrorKind::OwnerAttributionError));

    // (d) TrickSequence: wrong subset (omitted/extra chip) -> PhantomCardRecall + OrderSequenceError
    let p_seq = make_probe(
        ProbePayload::TrickSequence {
            trick_index: 0,
            candidate_chips: vec![],
        },
        ProbeAnswer::OrderedTrickSteps(vec![0, 1, 2]),
        12000,
    );
    let (acc, _) = score_probe(
        &p_seq,
        Some(&ProbeAnswer::OrderedTrickSteps(vec![0, 1])),
        3000,
        false,
    );
    assert!(acc < 1.0 && acc > 0.0);
    let c = classify_probe_error(
        &p_seq,
        Some(&ProbeAnswer::OrderedTrickSteps(vec![0, 1])),
        false,
        acc,
    );
    assert_eq!(c.primary_error, Some(MemoryErrorKind::PhantomCardRecall));
    assert!(c.secondary_errors.contains(&MemoryErrorKind::OrderSequenceError));

    // (e) Partial timeout (timed_out = true with non-empty selection scores partial * 0.85, not 0.0)
    let (acc_to, w_to) = score_probe(&p_unseen, Some(&ProbeAnswer::SuitMask(0b1100)), 7000, true);
    assert!((acc_to - 0.5).abs() < 1e-6);
    assert!((w_to - 0.425).abs() < 1e-6);

    // (f) HighestUnseenBoss targeting Pig -> MissedPig priority override
    let p_boss = make_probe(
        ProbePayload::HighestUnseenBoss,
        ProbeAnswer::CardId(card_id(12, 3)),
        5000,
    );
    let c = classify_probe_error(&p_boss, Some(&ProbeAnswer::CardId(card_id(11, 3))), false, 0.0);
    assert_eq!(c.primary_error, Some(MemoryErrorKind::MissedPig));
    assert!(c.secondary_errors.contains(&MemoryErrorKind::PhantomCardRecall));
}

#[test]
fn qa_mem_profile_ema_selectivity_drills_and_promotion_gates() {
    // 1. L1 report must NOT artificially dilute untested error EMAs (PassInferenceBlindness, OrderSequenceError)
    let cfg = RuleConfig::default();
    let mut gs = GameState::new(333, cfg, true, None);
    while !gs.is_terminal() {
        let v = gs.ai_view(gs.current_turn());
        gs.step(v.legal_actions[0]).unwrap();
    }
    let mut eng = MemoryEngine::new(
        MemoryConfig::combat_default(MemoryLevel::L1PigsAndBombs, 111),
        PlayerId(0),
        CardMask::EMPTY,
    )
    .unwrap();
    let p_l1 = make_probe(
        ProbePayload::MissingSuit {
            rank: 12,
            polarity: QueryPolarity::Unseen,
        },
        ProbeAnswer::SuitMask(0b1111),
        5000,
    );
    eng.submit_probe(p_l1, Some(ProbeAnswer::SuitMask(0b1111)), 1000, false);
    let report = eng
        .finalize_round(gs.public(), gs.reveal_hands_if_terminal())
        .unwrap();

    let mut prof = UserMemoryProfile::default();
    prof.error_ema[MemoryErrorKind::PassInferenceBlindness as usize] = 0.60;
    prof.error_ema[MemoryErrorKind::OrderSequenceError as usize] = 0.50;
    prof.update_from_report(&report, PlayerId(0));
    assert_eq!(prof.error_ema[MemoryErrorKind::PassInferenceBlindness as usize], 0.60);
    assert_eq!(prof.error_ema[MemoryErrorKind::OrderSequenceError as usize], 0.50);

    // 2. DrillFocused rounds must NOT increment combat_rounds or trigger promotion
    let mut eng_drill = MemoryEngine::new(
        MemoryConfig::drill_default(MemoryLevel::L1PigsAndBombs, 222),
        PlayerId(0),
        CardMask::EMPTY,
    )
    .unwrap();
    let p_d = make_probe(
        ProbePayload::MissingSuit {
            rank: 12,
            polarity: QueryPolarity::Unseen,
        },
        ProbeAnswer::SuitMask(0b1111),
        5000,
    );
    eng_drill.submit_probe(p_d, Some(ProbeAnswer::SuitMask(0b1111)), 1000, false);
    let rep_drill = eng_drill
        .finalize_round(gs.public(), gs.reveal_hands_if_terminal())
        .unwrap();
    let mut prof_drill = UserMemoryProfile::default();
    for _ in 0..15 {
        prof_drill.update_from_report(&rep_drill, PlayerId(0));
    }
    assert_eq!(prof_drill.level_mastery[0].combat_rounds, 0);
    assert_eq!(
        AdaptiveDrillScheduler::check_level_progression(
            &prof_drill,
            MemoryLevel::L1PigsAndBombs,
            1
        ),
        ProgressionRecommendation::Hold
    );

    // 3. L3 -> L4 requires late_phase_score_ema >= 70.0 as well as PassInferenceBlindness <= 0.20
    let mut l3_prof = UserMemoryProfile::default();
    l3_prof.level_mastery[MemoryLevel::L3MidHighInference.index()].combat_rounds = 8;
    l3_prof.level_mastery[MemoryLevel::L3MidHighInference.index()].probes_completed = 22;
    l3_prof.level_mastery[MemoryLevel::L3MidHighInference.index()].rolling_score_ema = 85.0;
    l3_prof.level_mastery[MemoryLevel::L3MidHighInference.index()].late_phase_score_ema = 65.0;
    assert_eq!(
        AdaptiveDrillScheduler::check_level_progression(
            &l3_prof,
            MemoryLevel::L3MidHighInference,
            1
        ),
        ProgressionRecommendation::Hold
    );
    l3_prof.level_mastery[MemoryLevel::L3MidHighInference.index()].late_phase_score_ema = 75.0;
    assert_eq!(
        AdaptiveDrillScheduler::check_level_progression(
            &l3_prof,
            MemoryLevel::L3MidHighInference,
            1
        ),
        ProgressionRecommendation::PromoteTo(MemoryLevel::L4Full52Presence)
    );

    // 4. Consecutive < 60 rounds trigger RemedialDrill
    l3_prof.level_mastery[MemoryLevel::L3MidHighInference.index()].consecutive_sub_60 = 3;
    assert!(matches!(
        AdaptiveDrillScheduler::check_level_progression(
            &l3_prof,
            MemoryLevel::L3MidHighInference,
            1
        ),
        ProgressionRecommendation::RemedialDrill(_)
    ));

    // 5. Determinism of find_drill_deal across all 6 archetypes with non-default RuleConfig
    let mut cfg_opt = RuleConfig::default();
    cfg_opt.toi_trang_quad_3_first_game = true;
    cfg_opt.toi_trang_same_color = true;
    for arch in DrillArchetype::ALL {
        let d1 = find_drill_deal(9876, arch, PlayerId(2), &l3_prof, &cfg_opt, true);
        let d2 = find_drill_deal(9876, arch, PlayerId(2), &l3_prof, &cfg_opt, true);
        assert_eq!(d1, d2);
        assert!(d1.attempts_used <= tienlen_memory::MAX_DRILL_FILTER_ATTEMPTS);
    }
}
