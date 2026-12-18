use tienlen_core::{
    beats_or_cuts, card_bit, cut_value, deal_hands, detect_toi_trang, generate_legal_moves_into,
    is_cut, legal_actions_from_view, normal_beats, parse_card_name, rank_of, thoi_penalty, Action,
    AiView, CardMask, Combo, ComboKind, GameMode, GameState, MoveError, MoveGenContext, MoveList,
    PackedMove, PenaltyTable, PlayerId, PublicEvent, PublicPhase, RuleConfig, ToiTrangKind,
    Xoshiro256PlusPlus, FULL_DECK_MASK, TWOS_MASK,
};

fn cards(names: &[&str]) -> CardMask {
    let mut m = 0u64;
    for &s in names {
        let id = parse_card_name(s).unwrap_or_else(|| panic!("invalid card name: {s}"));
        m |= 1u64 << id;
    }
    CardMask(m)
}

fn combo(names: &[&str]) -> Combo {
    Combo::from_mask(cards(names)).unwrap_or_else(|| panic!("invalid combo: {names:?}"))
}

fn make_four_hands_with_prefix(fixed: [&[&str]; 4], seed: u64) -> [CardMask; 4] {
    let mut hands = [CardMask::EMPTY; 4];
    let mut used = 0u64;
    for i in 0..4 {
        hands[i] = cards(fixed[i]);
        assert_eq!(used & hands[i].0, 0, "duplicate fixed card in seat {i}");
        used |= hands[i].0;
    }
    let mut remaining: Vec<u8> = (0..52u8).filter(|&id| (used & (1u64 << id)) == 0).collect();
    let mut rng = Xoshiro256PlusPlus::from_seed(seed);
    for idx in (1..remaining.len()).rev() {
        let j = rng.gen_range_usize(idx + 1);
        remaining.swap(idx, j);
    }
    let mut pos = 0usize;
    for h in &mut hands {
        while h.len() < 13 {
            h.insert(remaining[pos]);
            pos += 1;
        }
    }
    assert_eq!(pos, remaining.len());
    hands
}

fn sample_consistent_hands(view: &AiView, seed: u64) -> [CardMask; 4] {
    let unseen_mask = FULL_DECK_MASK & !view.my_hand.0 & !view.public.played_cards_mask.0;
    let mut unseen: Vec<u8> = CardMask(unseen_mask).iter().collect();
    let mut rng = Xoshiro256PlusPlus::from_seed(seed);
    for idx in (1..unseen.len()).rev() {
        let j = rng.gen_range_usize(idx + 1);
        unseen.swap(idx, j);
    }
    let mut sampled = [CardMask::EMPTY; 4];
    sampled[view.viewer.index()] = view.my_hand;
    let mut pos = 0usize;
    for seat in 0..4 {
        if seat == view.viewer.index() {
            continue;
        }
        for _ in 0..view.public.hand_counts[seat] {
            sampled[seat].insert(unseen[pos]);
            pos += 1;
        }
    }
    assert_eq!(pos, unseen.len());
    sampled
}

#[test]
fn qa_anti_cheat_isolation_cut_window_and_determinization() {
    let mut cfg = RuleConfig::default();
    cfg.must_play_3_spades_first_game = false;
    cfg.enable_toi_trang = false;

    // World A: P3 holds 4-Pairs (so P3 is first CutWindow candidate after P2's 2♠)
    let hands_a = [
        cards(&[
            "K♠", "3♦", "3♥", "4♦", "4♥", "5♦", "5♥", "7♦", "8♦", "9♦", "10♦", "J♦", "Q♦",
        ]),
        cards(&[
            "7♣", "8♣", "9♣", "10♣", "J♣", "Q♣", "K♣", "A♣", "A♠", "2♣", "2♦", "2♥", "7♥",
        ]),
        cards(&[
            "2♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "A♦", "A♥", "8♥", "9♥", "10♥", "J♥", "K♥",
        ]),
        cards(&[
            "3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "6♦", "6♥", "7♠", "K♦", "Q♥",
        ]),
    ];

    // World B: P1 holds 4-Pairs instead of P3 (P3 has no 4-Pairs, so P1 becomes CutWindow candidate)
    let hands_b = [
        hands_a[0],
        cards(&[
            "3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♣", "8♣", "9♣", "10♣", "2♣",
        ]),
        hands_a[2],
        cards(&[
            "6♦", "6♥", "7♠", "7♥", "J♣", "Q♣", "K♣", "A♣", "A♠", "K♦", "Q♥", "2♦", "2♥",
        ]),
    ];

    let mut gs_a = GameState::from_hands(hands_a, 11, cfg, false, Some(PlayerId(0))).unwrap();
    let mut gs_b = GameState::from_hands(hands_b, 11, cfg, false, Some(PlayerId(0))).unwrap();

    // Non-terminal must NEVER reveal hands
    assert!(gs_a.reveal_hands_if_terminal().is_none());

    for gs in [&mut gs_a, &mut gs_b] {
        gs.step(Action::Play(combo(&["K♠"]))).unwrap();
        gs.step(Action::Pass).unwrap(); // P1 passes
        gs.step(Action::Play(combo(&["2♠"]))).unwrap();
        gs.step(Action::Pass).unwrap(); // P3 passes
        gs.step(Action::Pass).unwrap(); // P0 passes -> CutWindow opens
        assert_eq!(gs.phase(), PublicPhase::CutWindow);
        assert!(gs.reveal_hands_if_terminal().is_none());
    }

    assert_eq!(gs_a.current_turn(), PlayerId(3));
    assert_eq!(gs_b.current_turn(), PlayerId(1));

    // P0 and P2 hold identical hands across World A and World B and are NOT the candidate:
    // their AiViews must conceal CutWindow and candidate completely and match bit-for-bit!
    for observer in [PlayerId(0), PlayerId(2)] {
        let va = gs_a.ai_view(observer);
        let vb = gs_b.ai_view(observer);
        assert_eq!(va.public.phase, PublicPhase::Playing);
        assert_eq!(va.public.current_turn, PlayerId(2));
        assert!(va.legal_actions.is_empty());
        assert_eq!(va, vb, "CutWindow leaked candidate identity to {observer}");
    }

    // Candidate P3 in World A: AiView IS in CutWindow, and determinization preserves AiView bit-for-bit
    let view_p3 = gs_a.ai_view(PlayerId(3));
    assert_eq!(view_p3.public.phase, PublicPhase::CutWindow);
    assert!(view_p3.legal_actions.contains(&Action::DeclineCutWindow));
    let sampled_p3 = sample_consistent_hands(&view_p3, 999);
    let det_p3 = GameState::from_view_determinization(&view_p3, sampled_p3).unwrap();
    assert_eq!(det_p3.ai_view(PlayerId(3)), view_p3);
    assert!(det_p3.reveal_hands_if_terminal().is_none());

    // Multi-candidate silent decline test: both P3 and P1 have 4-Pairs, both decline -> zero events
    let hands_both = make_four_hands_with_prefix(
        [
            &["K♠"],
            &["7♠", "7♣", "8♠", "8♣", "9♠", "9♣", "10♠", "10♣"],
            &["2♠"],
            &["3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣"],
        ],
        202,
    );
    let mut gs_both =
        GameState::from_hands(hands_both, 202, cfg, false, Some(PlayerId(0))).unwrap();
    gs_both.step(Action::Play(combo(&["K♠"]))).unwrap();
    gs_both.step(Action::Pass).unwrap();
    gs_both.step(Action::Play(combo(&["2♠"]))).unwrap();
    gs_both.step(Action::Pass).unwrap();
    gs_both.step(Action::Pass).unwrap();

    let events_before = gs_both.public().event_history.len();
    assert_eq!(gs_both.phase(), PublicPhase::CutWindow);
    assert_eq!(gs_both.current_turn(), PlayerId(3));
    // P1 is second candidate, so P1's AiView right now must STILL conceal CutWindow!
    assert_eq!(gs_both.ai_view(PlayerId(1)).public.phase, PublicPhase::Playing);
    gs_both.step(Action::DeclineCutWindow).unwrap();
    assert_eq!(gs_both.public().event_history.len(), events_before);
    assert_eq!(gs_both.phase(), PublicPhase::CutWindow);
    assert_eq!(gs_both.current_turn(), PlayerId(1));

    // P1 declines -> trick closes with only TrickWon added
    gs_both.step(Action::DeclineCutWindow).unwrap();
    assert_eq!(gs_both.phase(), PublicPhase::Playing);
    assert_eq!(gs_both.public().event_history.len(), events_before + 1);
    assert!(matches!(
        gs_both.public().event_history.last(),
        Some(PublicEvent::TrickWon {
            trick_winner: PlayerId(2),
            next_leader: PlayerId(2),
        })
    ));
}

#[test]
fn qa_invalid_determinization_and_invalid_deal_guards() {
    let cfg = RuleConfig::default();
    let mut gs = GameState::new(31415, cfg, true, None);
    if !gs.is_terminal() {
        let p = gs.current_turn();
        let act = gs.legal_actions(p)[0];
        gs.step(act).unwrap();
    }
    assert!(!gs.is_terminal());
    let viewer = gs.current_turn();
    let view = gs.ai_view(viewer);
    let valid = sample_consistent_hands(&view, 77);

    // 1. Mutate viewer hand -> rejected
    let mut bad_viewer = valid;
    bad_viewer[viewer.index()] = CardMask::EMPTY;
    assert_eq!(
        GameState::from_view_determinization(&view, bad_viewer),
        Err(MoveError::InvalidDeterminization)
    );

    // 2. Duplicate card across opponents -> rejected
    let mut dup_opp = valid;
    let opp_a = viewer.next().index();
    let opp_b = viewer.next().next().index();
    let card_a = dup_opp[opp_a].low_card();
    let card_b = dup_opp[opp_b].low_card();
    dup_opp[opp_b].remove(card_b);
    dup_opp[opp_b].insert(card_a);
    assert_eq!(
        GameState::from_view_determinization(&view, dup_opp),
        Err(MoveError::InvalidDeterminization)
    );

    // 3. Card already in played_cards_mask -> rejected
    if let Some(played_card) = view.public.played_cards_mask.iter().next() {
        let mut played_overlap = valid;
        let c = played_overlap[opp_a].low_card();
        played_overlap[opp_a].remove(c);
        played_overlap[opp_a].insert(played_card);
        assert_eq!(
            GameState::from_view_determinization(&view, played_overlap),
            Err(MoveError::InvalidDeterminization)
        );
    }

    // 4. Out-of-range bit (>= 52) -> rejected
    let mut high_bit = valid;
    let c = high_bit[opp_a].low_card();
    high_bit[opp_a].remove(c);
    high_bit[opp_a].0 |= 1u64 << 52;
    assert_eq!(
        GameState::from_view_determinization(&view, high_bit),
        Err(MoveError::InvalidDeterminization)
    );

    // 5. Invalid deals rejected by GameState::from_hands
    let dealt = deal_hands(1);
    let mut bad_deal_bit = dealt;
    bad_deal_bit[0].0 |= 1u64 << 53;
    assert_eq!(
        GameState::from_hands(bad_deal_bit, 1, cfg, true, None),
        Err(MoveError::InvalidDeal)
    );
    let mut dup_deal = dealt;
    dup_deal[1] = dup_deal[0];
    assert_eq!(
        GameState::from_hands(dup_deal, 1, cfg, true, None),
        Err(MoveError::InvalidDeal)
    );
}

#[test]
fn qa_combo_boundaries_forged_combos_and_suit_tie_breakers() {
    // Boundary valid & invalid Straight lengths
    assert!(Combo::from_mask(cards(&["3♠", "4♣"])).is_none());
    assert_eq!(
        Combo::from_mask(cards(&["Q♠", "K♣", "A♥"])).unwrap().kind,
        ComboKind::Straight(3)
    );
    assert_eq!(
        Combo::from_mask(cards(&[
            "3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠"
        ]))
        .unwrap()
        .kind,
        ComboKind::Straight(12)
    );
    // Rank 2 strictly forbidden in Straights & ConsecutivePairs
    assert!(Combo::from_mask(cards(&["A♠", "2♣", "3♦"])).is_none());
    assert!(Combo::from_mask(cards(&["2♠", "3♣", "4♦"])).is_none());
    assert!(Combo::from_mask(cards(&["Q♠", "K♣", "A♦", "2♥"])).is_none());
    assert!(Combo::from_mask(cards(&["K♠", "K♣", "A♠", "A♣", "2♠", "2♣"])).is_none());
    assert!(Combo::from_mask(cards(&["2♠", "2♣", "3♠", "3♣", "4♠", "4♣"])).is_none());

    // Boundary ConsecutivePairs lengths: 2 rejected, 3..=6 accepted, malformed rejected
    assert!(Combo::from_mask(cards(&["3♠", "3♣", "4♠", "4♣"])).is_none());
    assert!(Combo::from_mask(cards(&["3♠", "3♣", "4♠", "4♣", "6♠", "6♣"])).is_none());
    assert!(Combo::from_mask(cards(&["3♠", "3♣", "3♦", "4♠", "4♣", "5♠"])).is_none());
    assert!(Combo::from_mask(cards(&["3♠", "3♣", "3♦", "3♥", "4♠", "4♣"])).is_none());
    for (len, names) in [
        (3u8, &["Q♠", "Q♣", "K♠", "K♣", "A♦", "A♥"][..]),
        (
            4,
            &["3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣"][..],
        ),
        (
            5,
            &[
                "3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣",
            ][..],
        ),
        (
            6,
            &[
                "9♠", "9♣", "10♠", "10♣", "J♠", "J♣", "Q♠", "Q♣", "K♠", "K♣", "A♠", "A♥",
            ][..],
        ),
    ] {
        assert_eq!(
            Combo::from_mask(cards(names)).unwrap().kind,
            ComboKind::ConsecutivePairs(len)
        );
    }

    // 12-card Straight tie-breaker: top suit ONLY
    let st12_low = combo(&[
        "3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "J♥", "Q♥", "K♥", "A♦",
    ]);
    let st12_high = combo(&[
        "3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♥",
    ]);
    assert!(normal_beats(st12_high, st12_low));
    assert!(!normal_beats(st12_low, st12_high));

    // Forged Combo struct must be rejected by GameState::step and try_out_of_turn_cut
    let mut cfg = RuleConfig::default();
    cfg.must_play_3_spades_first_game = false;
    cfg.enable_toi_trang = false;
    let hands = make_four_hands_with_prefix(
        [
            &["3♠", "3♣", "2♠"],
            &["4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣"],
            &[],
            &[],
        ],
        404,
    );
    let mut gs = GameState::from_hands(hands, 404, cfg, false, Some(PlayerId(0))).unwrap();
    let forged = Combo {
        kind: ComboKind::Single,
        mask: cards(&["3♠", "3♣"]),
        high_card: parse_card_name("3♣").unwrap(),
    };
    assert_eq!(gs.step(Action::Play(forged)), Err(MoveError::InvalidCombo));
    gs.step(Action::Play(combo(&["2♠"]))).unwrap();
    let forged_cut = Combo {
        kind: ComboKind::ConsecutivePairs(4),
        mask: cards(&["4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣"]),
        high_card: 0, // tampered high_card
    };
    assert_eq!(
        gs.try_out_of_turn_cut(PlayerId(1), forged_cut),
        Err(MoveError::InvalidCombo)
    );
}

#[test]
fn qa_full_cut_matrix_and_5_6_pairs_and_brute_force_movegen() {
    let s_a = combo(&["A♥"]);
    let s_2b = combo(&["2♠"]);
    let s_2r = combo(&["2♥"]);
    let p_a = combo(&["A♦", "A♥"]);
    let p_2b = combo(&["2♠", "2♣"]);
    let p_2r = combo(&["2♦", "2♥"]);
    let t_a = combo(&["A♠", "A♣", "A♦"]);
    let t_2 = combo(&["2♠", "2♣", "2♦"]);
    let st3 = combo(&["Q♠", "K♣", "A♥"]);
    let cp3_lo = combo(&["3♠", "3♣", "4♠", "4♣", "5♠", "5♣"]);
    let cp3_hi = combo(&["3♦", "3♥", "4♦", "4♥", "5♦", "5♥"]);
    let q_lo = combo(&["4♠", "4♣", "4♦", "4♥"]);
    let q_hi = combo(&["9♠", "9♣", "9♦", "9♥"]);
    let cp4_lo = combo(&["3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣"]);
    let cp4_hi = combo(&["7♠", "7♣", "8♠", "8♣", "9♠", "9♣", "10♠", "10♣"]);
    let cp5_lo = combo(&["3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣"]);
    let cp5_hi = combo(&["8♠", "8♣", "9♠", "9♣", "10♠", "10♣", "J♠", "J♣", "Q♠", "Q♣"]);
    let cp6_lo = combo(&[
        "3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣", "8♠", "8♣",
    ]);
    let cp6_hi = combo(&[
        "9♠", "9♣", "10♠", "10♣", "J♠", "J♣", "Q♠", "Q♣", "K♠", "K♣", "A♦", "A♥",
    ]);

    // Triple(2) MUST BE strictly uncuttable by all bombs
    for bomb in [cp3_hi, q_hi, cp4_hi, cp5_hi, cp6_hi] {
        assert!(!beats_or_cuts(bomb, t_2));
        assert!(!beats_or_cuts(bomb, t_a));
        assert!(!beats_or_cuts(bomb, st3));
    }

    // 3-Pairs cuts Single(2) and lower 3-Pairs only; NEVER Pair(2)
    assert!(beats_or_cuts(cp3_lo, s_2b));
    assert!(beats_or_cuts(cp3_lo, s_2r));
    assert!(!beats_or_cuts(cp3_lo, s_a));
    assert!(!beats_or_cuts(cp3_lo, p_2b));
    assert!(!beats_or_cuts(cp3_lo, p_2r));
    assert!(beats_or_cuts(cp3_hi, cp3_lo));
    assert!(!beats_or_cuts(cp3_lo, cp3_hi));

    // Quad cuts Single(2), Pair(2), 3-Pairs, lower Quad; NEVER 4/5/6-Pairs
    assert!(beats_or_cuts(q_lo, s_2r));
    assert!(beats_or_cuts(q_lo, p_2b));
    assert!(beats_or_cuts(q_lo, p_2r));
    assert!(!beats_or_cuts(q_lo, p_a));
    assert!(beats_or_cuts(q_lo, cp3_hi));
    assert!(beats_or_cuts(q_hi, q_lo));
    assert!(!beats_or_cuts(q_lo, q_hi));
    assert!(!beats_or_cuts(q_hi, cp4_lo));
    assert!(!beats_or_cuts(q_hi, cp5_lo));
    assert!(!beats_or_cuts(q_hi, cp6_lo));

    // 4-Pairs, 5-Pairs, 6-Pairs dominance chain
    for big in [cp4_lo, cp5_lo, cp6_lo] {
        assert!(beats_or_cuts(big, s_2r));
        assert!(beats_or_cuts(big, p_2r));
        assert!(beats_or_cuts(big, cp3_hi));
        assert!(beats_or_cuts(big, q_hi));
    }
    assert!(beats_or_cuts(cp4_hi, cp4_lo));
    assert!(!beats_or_cuts(cp4_hi, cp5_lo));
    assert!(!beats_or_cuts(cp4_hi, cp6_lo));
    assert!(beats_or_cuts(cp5_lo, cp4_hi));
    assert!(beats_or_cuts(cp5_hi, cp5_lo));
    assert!(!beats_or_cuts(cp5_hi, cp6_lo));
    assert!(beats_or_cuts(cp6_lo, cp5_hi));
    assert!(beats_or_cuts(cp6_hi, cp6_lo));
    assert!(!beats_or_cuts(cp6_lo, cp6_hi));

    // Verify cut_value for 5-Pairs and 6-Pairs + is_cut on free lead vs bomb-on-bomb
    let pt = PenaltyTable::default();
    assert_eq!(cut_value(cp5_lo, &pt), 16);
    assert_eq!(cut_value(cp6_lo, &pt), 20);
    assert!(!is_cut(cp5_lo, None));
    assert!(is_cut(cp6_hi, Some(cp6_lo)));

    // Exhaustive brute-force cross-check of generate_legal_moves_into across 250 random hands & ALL table classes
    let tables = [
        None,
        Some(s_2r),
        Some(p_2r),
        Some(t_2),
        Some(st3),
        Some(combo(&[
            "3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠",
        ])),
        Some(cp3_lo),
        Some(q_lo),
        Some(cp4_lo),
        Some(cp5_lo),
        Some(cp6_lo),
    ];
    let mut rng = Xoshiro256PlusPlus::from_seed(0xC0FFEE_2026);
    let mut list = MoveList::new();
    for idx in 0..250usize {
        let hand = deal_hands(50_000 + idx as u64)[idx & 3];
        let mut ids = [0u8; 13];
        for (i, id) in hand.iter().enumerate() {
            ids[i] = id;
        }
        let table = tables[rng.gen_range_usize(tables.len())];
        let forbid_2 = (idx & 1) == 1;
        let must_3s = table.is_none() && (hand.0 & 1) != 0 && (idx % 5 == 0);
        let ctx = MoveGenContext {
            hand,
            prev_combo: table,
            must_include_3_spades: must_3s,
            forbid_ending_with_2: forbid_2,
            allow_pass_when_stuck: forbid_2 && table.is_none(),
            is_cut_window_only: false,
            bypass_pass_lock_4_pairs_only: false,
        };
        generate_legal_moves_into(&ctx, &mut list);
        let mut got: Vec<PackedMove> = list.as_slice().to_vec();
        got.sort_by_key(|pm| pm.0);

        let mut expected: Vec<PackedMove> = Vec::new();
        for sub in 1u16..(1u16 << 13) {
            let mut m = 0u64;
            for b in 0..13 {
                if (sub & (1 << b)) != 0 {
                    m |= card_bit(ids[b]);
                }
            }
            if let Some(c) = Combo::from_mask(CardMask(m)) {
                if must_3s && (c.mask.0 & 1) == 0 {
                    continue;
                }
                if forbid_2 && c.mask == hand && (c.mask.0 & TWOS_MASK) != 0 {
                    continue;
                }
                if let Some(prev) = table {
                    if !beats_or_cuts(c, prev) {
                        continue;
                    }
                }
                expected.push(PackedMove::from_combo(c));
            }
        }
        if table.is_some() || (forbid_2 && expected.is_empty()) {
            expected.push(PackedMove::PASS);
        }
        expected.sort_by_key(|pm| pm.0);
        assert_eq!(got, expected, "movegen mismatch at idx={idx}");
    }
}

#[test]
fn qa_four_pairs_pass_then_cut_and_win_immediately() {
    let mut cfg = RuleConfig::default();
    cfg.must_play_3_spades_first_game = false;
    cfg.enable_toi_trang = false;

    // Case A: DemLa — P1 passes early in trick, then cuts P2's 2♥ via TrickCloseCutWindow with P1's LAST 8 cards (4-Pairs) and wins immediately!
    let hands_cw_win = [
        cards(&["K♠", "3♠", "3♣", "3♦", "3♥", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "10♦", "J♦"]),
        cards(&[
            "7♠", "7♣", "8♠", "8♣", "9♠", "9♣", "10♠", "10♣", "4♥", "5♥", "6♥", "7♥", "8♥",
        ]),
        cards(&["2♥", "Q♠", "Q♣", "Q♦", "Q♥", "K♣", "K♦", "K♥", "A♠", "A♣", "A♦", "A♥", "2♠"]),
        cards(&["9♥", "10♥", "J♠", "J♣", "J♥", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "2♣", "2♦"]),
    ];
    let mut gs = GameState::from_hands(hands_cw_win, 1, cfg, false, Some(PlayerId(1))).unwrap();
    // P1 first sheds 5-card straight 4♥..8♥ so P1 holds ONLY the 4-Pairs (8 cards)
    gs.step(Action::Play(combo(&["4♥", "5♥", "6♥", "7♥", "8♥"])))
        .unwrap();
    gs.step(Action::Pass).unwrap(); // P2 passes (still 13 cards)
    gs.step(Action::Pass).unwrap(); // P3 passes (still 13 cards)
    gs.step(Action::Pass).unwrap(); // P0 passes (still 13 cards)
    // P1 leads single? Wait: P1 only has 4-Pairs left, so let P0 take lead first by P1 passing on P0's lead!
    // Restart cleanly: give P1 a 5-card straight + 4-Pairs, have P1 lead 4♥..8♥, P0 beats with 4♦..8♦!
    let _ = gs;

    let hands_cw_win2 = [
        cards(&["K♠", "3♠", "3♣", "3♦", "3♥", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "10♦", "J♦"]),
        cards(&[
            "7♠", "7♣", "8♠", "8♣", "9♠", "9♣", "10♠", "10♣", "4♥", "5♥", "6♥", "7♥", "8♥",
        ]),
        cards(&["2♥", "Q♠", "Q♣", "Q♦", "Q♥", "K♣", "K♦", "K♥", "A♠", "A♣", "A♦", "A♥", "2♠"]),
        cards(&["9♥", "10♥", "J♠", "J♣", "J♥", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "2♣", "2♦"]),
    ];
    // Give P0 4♠..8♥? P0 already has 4♦..8♦ (doesn't beat 4♥..8♥ since 8♦ < 8♥); swap 8♦ <-> 8♥? Let P1 lead 4♦..8♦ and P0 beat with 4♥..8♥!
    let _ = hands_cw_win2;
    let hands_cw_win3 = [
        cards(&["K♠", "3♠", "3♣", "3♦", "3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♦", "10♦", "J♦"]),
        cards(&[
            "7♠", "7♣", "8♠", "8♣", "9♠", "9♣", "10♠", "10♣", "4♦", "5♦", "6♦", "7♦", "8♦",
        ]),
        cards(&["2♥", "Q♠", "Q♣", "Q♦", "Q♥", "K♣", "K♦", "K♥", "A♠", "A♣", "A♦", "A♥", "2♠"]),
        cards(&["9♥", "10♥", "J♠", "J♣", "J♥", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "2♣", "2♦"]),
    ];
    let mut gs3 = GameState::from_hands(hands_cw_win3, 2, cfg, false, Some(PlayerId(1))).unwrap();
    // 1. P1 leads 4♦..8♦ (leaving P1 with ONLY 7♠7♣-8♠8♣-9♠9♣-10♠10♣ = 8 cards)
    gs3.step(Action::Play(combo(&["4♦", "5♦", "6♦", "7♦", "8♦"])))
        .unwrap();
    gs3.step(Action::Pass).unwrap(); // P2 passes (13)
    gs3.step(Action::Pass).unwrap(); // P3 passes (13)
    gs3.step(Action::Play(combo(&["4♥", "5♥", "6♥", "7♥", "8♥"])))
        .unwrap(); // P0 beats! (8 cards left)
    gs3.step(Action::Pass).unwrap(); // P1 passes -> P1 is now free-lead loser, P0 wins trick!
    // 2. P0 leads K♠ -> P1 PASSES (passed_mask |= P1) -> P2 plays 2♥ -> P3 passes -> P0 passes -> CutWindow for P1!
    gs3.step(Action::Play(combo(&["K♠"]))).unwrap();
    gs3.step(Action::Pass).unwrap(); // P1 passed!
    gs3.step(Action::Play(combo(&["2♥"]))).unwrap();
    gs3.step(Action::Pass).unwrap(); // P3 passes
    gs3.step(Action::Pass).unwrap(); // P0 passes
    assert_eq!(gs3.phase(), PublicPhase::CutWindow);
    assert_eq!(gs3.current_turn(), PlayerId(1));

    // P1 plays its LAST 8 cards (4-Pairs) inside CutWindow and wins immediately!
    gs3.step(Action::Play(combo(&[
        "7♠", "7♣", "8♠", "8♣", "9♠", "9♣", "10♠", "10♣",
    ])))
    .unwrap();
    assert!(gs3.is_terminal());
    assert_eq!(gs3.public().public_scores_delta, [0, 6, -6, 0]);
    // P0: 7 cards left + Quad 3 (10) = 17
    // P2: 12 cards left + Quad Q (10) + Quad A (10) + 2♠ (3) = 35 + cut (6) = 41
    // P3: 13 cards (Cóng = 26) + 3-Pairs 44-55-66 (6) + 2♣(3) + 2♦(6) = 41
    // P1: 17 + 41 + 41 = 99!
    assert_eq!(gs3.round_scores(), Some([-17, 99, -41, -41]));

    // Case B: Mid-trick out-of-turn 4-Pairs cut AFTER passing earlier in the trick and winning immediately!
    let mut gs_oot =
        GameState::from_hands(hands_cw_win3, 2, cfg, false, Some(PlayerId(1))).unwrap();
    gs_oot
        .step(Action::Play(combo(&["4♦", "5♦", "6♦", "7♦", "8♦"])))
        .unwrap();
    gs_oot.step(Action::Pass).unwrap();
    gs_oot.step(Action::Pass).unwrap();
    gs_oot
        .step(Action::Play(combo(&["4♥", "5♥", "6♥", "7♥", "8♥"])))
        .unwrap();
    gs_oot.step(Action::Pass).unwrap();
    gs_oot.step(Action::Play(combo(&["K♠"]))).unwrap();
    gs_oot.step(Action::Pass).unwrap(); // P1 passed!
    gs_oot.step(Action::Play(combo(&["2♥"]))).unwrap(); // Turn is now P3!
    assert_eq!(gs_oot.current_turn(), PlayerId(3));
    assert!(gs_oot.can_cut_out_of_turn(PlayerId(1)));
    gs_oot
        .try_out_of_turn_cut(
            PlayerId(1),
            combo(&["7♠", "7♣", "8♠", "8♣", "9♠", "9♣", "10♠", "10♣"]),
        )
        .unwrap();
    assert!(gs_oot.is_terminal());
    assert_eq!(gs_oot.round_scores(), Some([-17, 99, -41, -41]));

    // Case C: CutWindow bomb-on-bomb over-cut by passed player (same ranks, higher top suit!)
    let hands_overcut = make_four_hands_with_prefix(
        [
            &["K♠"],
            &["3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣"],
            &["2♠"],
            &["3♦", "3♥", "4♦", "4♥", "5♦", "5♥", "6♦", "6♥"],
        ],
        303,
    );
    let mut gs_oc =
        GameState::from_hands(hands_overcut, 303, cfg, false, Some(PlayerId(0))).unwrap();
    gs_oc.step(Action::Play(combo(&["K♠"]))).unwrap();
    gs_oc.step(Action::Pass).unwrap(); // P1 passes
    gs_oc.step(Action::Play(combo(&["2♠"]))).unwrap();
    gs_oc.step(Action::Pass).unwrap(); // P3 passes
    gs_oc.step(Action::Pass).unwrap(); // P0 passes -> CutWindow for P3!
    assert_eq!(gs_oc.phase(), PublicPhase::CutWindow);
    assert_eq!(gs_oc.current_turn(), PlayerId(3));
    gs_oc.step(Action::DeclineCutWindow).unwrap(); // P3 passes CutWindow -> opens for P1!
    assert_eq!(gs_oc.phase(), PublicPhase::CutWindow);
    assert_eq!(gs_oc.current_turn(), PlayerId(1));
    gs_oc
        .step(Action::Play(combo(&[
            "3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣",
        ])))
        .unwrap();
    // P2 has not passed yet -> P2 passes -> now P3's cut_declined_mask was reset, so CutWindow opens for P3!
    assert_eq!(gs_oc.current_turn(), PlayerId(2));
    gs_oc.step(Action::Pass).unwrap();
    assert_eq!(gs_oc.phase(), PublicPhase::CutWindow);
    assert_eq!(gs_oc.current_turn(), PlayerId(3));
    gs_oc
        .step(Action::Play(combo(&[
            "3♦", "3♥", "4♦", "4♥", "5♦", "5♥", "6♦", "6♥",
        ])))
        .unwrap();
    // Everyone else passed -> trick closes, P1 pays P3 3 (2♠) + 12 (4-Pairs) = 15!
    assert_eq!(gs_oc.public().public_scores_delta, [0, -15, 0, 15]);
}

#[test]
fn qa_nhat_nhi_ba_bet_finishing_cutter_immunity_and_cong() {
    let mut cfg = RuleConfig::default();
    cfg.game_mode = GameMode::NhatNhiBaBet;
    cfg.must_play_3_spades_first_game = false;
    cfg.enable_toi_trang = false;

    let nh_hands = [
        cards(&[
            "K♠", "4♥", "5♥", "6♥", "7♥", "8♥", "10♥", "K♥", "A♣", "A♦", "A♥", "2♣", "2♦",
        ]),
        cards(&[
            "3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "4♦", "5♦", "6♦", "7♦", "8♦",
        ]),
        cards(&[
            "2♥", "8♠", "8♣", "9♠", "9♣", "10♠", "10♣", "J♠", "J♣", "Q♠", "Q♣", "A♠", "2♠",
        ]),
        cards(&[
            "3♦", "3♥", "7♠", "7♣", "K♣", "K♦", "9♦", "9♥", "10♦", "J♦", "J♥", "Q♦", "Q♥",
        ]),
    ];
    let mut gs = GameState::from_hands(nh_hands, 1, cfg, false, Some(PlayerId(1))).unwrap();
    // P1 sheds 4♦..8♦, P0 beats 4♥..8♥, P1 passes
    gs.step(Action::Play(combo(&["4♦", "5♦", "6♦", "7♦", "8♦"])))
        .unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Play(combo(&["4♥", "5♥", "6♥", "7♥", "8♥"])))
        .unwrap();
    gs.step(Action::Pass).unwrap();

    // P0 leads K♠ -> P1 passes -> P2 plays 2♥ -> P3 passes -> P0 passes -> CutWindow for P1!
    gs.step(Action::Play(combo(&["K♠"]))).unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Play(combo(&["2♥"]))).unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Pass).unwrap();
    assert_eq!(gs.phase(), PublicPhase::CutWindow);
    assert_eq!(gs.current_turn(), PlayerId(1));

    // P1 cuts P2's 2♥ with 33-44-55-66 and finishes 1st!
    gs.step(Action::Play(combo(&[
        "3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣",
    ])))
    .unwrap();
    assert!(!gs.is_terminal());
    assert_eq!(gs.public().finished_order, vec![PlayerId(1)]);
    // P1 collected +6 immediately from P2!
    assert_eq!(gs.public().public_scores_delta, [0, 6, -6, 0]);
    // P2 was NOT in passed_mask, so P2 gets turn and over-cuts with 5-Pairs (8..Q)
    assert_eq!(gs.current_turn(), PlayerId(2));
    gs.step(Action::Play(combo(&[
        "8♠", "8♣", "9♠", "9♣", "10♠", "10♣", "J♠", "J♣", "Q♠", "Q♣",
    ])))
    .unwrap();
    // P1 is finished -> immune -> P2 gets free lead with [A♠, 2♠] (and P1 was NOT charged)!
    assert_eq!(gs.public().public_scores_delta, [0, 6, -6, 0]);
    assert_eq!(gs.current_turn(), PlayerId(2));
    assert!(gs.public().current_trick.is_none());

    // P2 finishes 2nd (plays 2♠ then A♠), P0 beats A♠ with 2♣ and finishes 3rd while P3 NEVER played (13 cards + JJ-QQ-KK 3-Pairs = Cóng 12 + thoi 6 = 18)!
    gs.step(Action::Play(combo(&["2♠"]))).unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Play(combo(&["A♠"]))).unwrap(); // P2 finishes 2nd!
    assert_eq!(gs.public().finished_order, vec![PlayerId(1), PlayerId(2)]);
    gs.step(Action::Pass).unwrap(); // P3 passes (still 13 cards)
    gs.step(Action::Play(combo(&["2♣"]))).unwrap(); // P0 beats A♠; P3 already passed -> trick closes, P0 gets free lead!
    // Shed P0's remaining 6 cards: 10♥, K♥, A♣A♦A♥, 2♦
    gs.step(Action::Play(combo(&["10♥"]))).unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Play(combo(&["K♥"]))).unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Play(combo(&["A♣", "A♦", "A♥"]))).unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Play(combo(&["2♦"]))).unwrap(); // P0 finishes 3rd!
    assert!(gs.is_terminal());
    // Placement: 1st=P1, 2nd=P2, 3rd=P0, 4th(Bét)=P3 (13 cards -> Cóng=12, thoi(JJ-QQ-KK)=6)
    assert_eq!(gs.round_scores(), Some([-3, 24, -3, -18]));
}

#[test]
fn qa_toi_trang_all_tiers_and_thoi_dp_against_brute_force() {
    let mut cfg = RuleConfig::default();
    cfg.toi_trang_quad_3_first_game = true;
    cfg.toi_trang_same_color = true;

    // Verify all 7 ToiTrang tiers + non-3♠ starting_player tie-breaker
    let h_six_cp = cards(&[
        "3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣", "8♠", "8♣", "2♥",
    ]);
    let h_four_2 = cards(&[
        "2♠", "2♣", "2♦", "2♥", "3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "10♦", "J♦",
    ]);
    let h_dragon = cards(&[
        "3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "J♥", "Q♥", "K♥", "A♥", "9♠",
    ]);
    // Clean up unused variable & verify 9..A 6-consecutive-pairs
    let h_six_cp_hi = cards(&[
        "9♣", "9♠", "10♣", "10♠", "J♣", "J♠", "Q♣", "Q♠", "K♣", "K♠", "A♠", "A♣", "A♦",
    ]);
    assert_eq!(
        detect_toi_trang(h_six_cp_hi, &cfg, true),
        Some(ToiTrangKind::SixConsecutivePairs)
    );
    assert_eq!(
        detect_toi_trang(h_six_cp, &cfg, true),
        Some(ToiTrangKind::SixConsecutivePairs)
    );
    assert_eq!(
        detect_toi_trang(h_four_2, &cfg, true),
        Some(ToiTrangKind::FourTwos)
    );
    assert_eq!(
        detect_toi_trang(h_dragon, &cfg, true),
        Some(ToiTrangKind::DragonStraight)
    );
    // Note: h_five_cp above actually has 6 consecutive pairs (9..A)! Make a 5-consec-pair non-6-consec hand:
    let h_five_cp_exact = cards(&[
        "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣", "8♠", "8♣", "J♦", "Q♦", "K♦",
    ]);
    assert_eq!(
        detect_toi_trang(h_five_cp_exact, &cfg, true),
        Some(ToiTrangKind::FiveConsecutivePairs)
    );

    // SixPairs with Quad (counts as 2) + Triple (counts as 1) + Pair(2) + 2 Pairs = 6 pairs
    let h_six_pairs = cards(&[
        "3♠", "3♣", "3♦", "3♥", "5♠", "5♣", "5♦", "7♠", "7♣", "9♠", "9♣", "2♠", "2♣",
    ]);
    assert_eq!(
        detect_toi_trang(h_six_pairs, &cfg, false),
        Some(ToiTrangKind::SixPairs)
    );

    let h_all_black = cards(&[
        "3♠", "3♣", "5♠", "6♣", "7♠", "8♣", "9♠", "10♣", "J♠", "Q♣", "K♠", "A♣", "2♣",
    ]);
    assert_eq!(
        detect_toi_trang(h_all_black, &cfg, false),
        Some(ToiTrangKind::SameColor)
    );

    // Tie-breaker with is_first_game = false and prev_winner = Some(PlayerId(2)):
    // P2 and P0 both have DragonStraight -> P2 (distance 0) beats P0 (distance 2)
    let h_tie_subsequent = [
        cards(&["3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠", "2♠"]),
        cards(&["3♣", "3♦", "4♣", "4♦", "5♣", "5♦", "6♣", "6♦", "7♣", "7♦", "8♣", "8♦", "2♣"]),
        cards(&["3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "J♥", "Q♥", "K♥", "A♥", "2♦"]),
        cards(&["9♣", "9♦", "10♣", "10♦", "J♣", "J♦", "Q♣", "Q♦", "K♣", "K♦", "A♣", "A♦", "2♥"]),
    ];
    // Note: P1 has 6 consec pairs (Tier 1) and P3 has 6 consec pairs (Tier 1)! Wait: use NhatNhiBaBet to test P1 vs P3 at Tier 1 with prev_winner = P2 -> P3 (dist 1 from P2) beats P1 (dist 3 from P2)!
    let mut cfg_nh = cfg;
    cfg_nh.game_mode = GameMode::NhatNhiBaBet;
    let gs_tie =
        GameState::from_hands(h_tie_subsequent, 1, cfg_nh, false, Some(PlayerId(2))).unwrap();
    assert!(gs_tie.is_terminal());
    assert_eq!(gs_tie.round_scores(), Some([-12, -12, -12, 36]));

    // Brute-force verification of thoi_penalty across 500 dense & random hands
    fn bf_thoi(counts: &mut [u8; 12], penalties: &PenaltyTable) -> i32 {
        let mut best = 0;
        for r in 0..12 {
            if counts[r] == 4 {
                counts[r] -= 4;
                best = best.max(penalties.quad + bf_thoi(counts, penalties));
                counts[r] += 4;
            }
            for k in 3..=6 {
                if r + k <= 12 && (r..r + k).all(|idx| counts[idx] >= 2) {
                    for idx in r..r + k {
                        counts[idx] -= 2;
                    }
                    best = best.max(penalties.consecutive_pairs(k as u8) + bf_thoi(counts, penalties));
                    for idx in r..r + k {
                        counts[idx] += 2;
                    }
                }
            }
        }
        best
    }

    let custom_pt = PenaltyTable {
        black_2: 4,
        red_2: 7,
        three_pairs: 9,
        quad: 10,
        four_pairs: 12,
        five_pairs: 16,
        six_pairs: 25,
    };

    let dense_cases = [
        cards(&[
            "3♠", "3♣", "3♦", "3♥", "4♠", "4♣", "4♦", "4♥", "5♠", "5♣", "5♦", "5♥", "2♥",
        ]),
        cards(&[
            "3♠", "3♣", "3♦", "3♥", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "6♦", "6♥", "2♠",
        ]),
        cards(&[
            "3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣", "8♠", "8♣", "2♦",
        ]),
        cards(&[
            "3♠", "3♣", "3♦", "3♥", "4♠", "4♣", "4♦", "4♥", "5♠", "5♣", "6♠", "6♣", "7♠",
        ]),
    ];

    let mut test_hands: Vec<CardMask> = dense_cases.to_vec();
    for s in 0..125u64 {
        test_hands.extend_from_slice(&deal_hands(80_000 + s));
    }

    for pt in [PenaltyTable::default(), custom_pt] {
        for &h in &test_hands {
            let mut counts = [0u8; 12];
            let mut twos = 0i32;
            for id in h.iter() {
                let r = rank_of(id) as usize;
                if r == 12 {
                    twos += if (id & 3) < 2 { pt.black_2 } else { pt.red_2 };
                } else {
                    counts[r] += 1;
                }
            }
            let expected = twos + bf_thoi(&mut counts, &pt);
            assert_eq!(thoi_penalty(h, &pt), expected, "thoi DP mismatch on {h}");
        }
    }
}

#[test]
fn qa_forbid_2_stuck_on_twos_and_four_pairs_disabled_flag() {
    // 1. When four_pairs_no_turn_needed = false, TrickCloseCutWindow must NOT open
    let mut cfg_no_cw = RuleConfig::default();
    cfg_no_cw.must_play_3_spades_first_game = false;
    cfg_no_cw.enable_toi_trang = false;
    cfg_no_cw.four_pairs_no_turn_needed = false;

    let hands = make_four_hands_with_prefix(
        [
            &["K♠"],
            &["3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣"],
            &["2♠"],
            &["7♠"],
        ],
        606,
    );
    let mut gs = GameState::from_hands(hands, 606, cfg_no_cw, false, Some(PlayerId(0))).unwrap();
    gs.step(Action::Play(combo(&["K♠"]))).unwrap();
    gs.step(Action::Pass).unwrap(); // P1 passed
    gs.step(Action::Play(combo(&["2♠"]))).unwrap();
    gs.step(Action::Pass).unwrap(); // P3
    gs.step(Action::Pass).unwrap(); // P0 -> trick MUST close immediately without CutWindow!
    assert_eq!(gs.phase(), PublicPhase::Playing);
    assert_eq!(gs.current_turn(), PlayerId(2));
    assert!(gs.public().current_trick.is_none());

    // 2. Contract consistency between legal_actions(p) and step(Action) on free lead with forbid_ending_with_2 = true
    // Setup NhatNhiBaBet where P3 already finished, P0 holds [2♠, 2♣], P1 holds [2♦], P2 holds [2♥].
    let mut cfg_f2 = RuleConfig::default();
    cfg_f2.game_mode = GameMode::NhatNhiBaBet;
    cfg_f2.must_play_3_spades_first_game = false;
    cfg_f2.enable_toi_trang = false;
    cfg_f2.forbid_ending_with_2 = true;

    let hands_f2 = [
        cards(&[
            "3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "2♠", "2♣",
        ]),
        cards(&[
            "3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "10♣", "J♣", "Q♣", "K♣", "A♣", "2♦",
        ]),
        cards(&[
            "3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "10♦", "J♦", "Q♦", "K♦", "A♦", "2♥",
        ]),
        cards(&[
            "3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "J♥", "Q♥", "K♥", "A♥", "A♠",
        ]),
    ];
    let mut gs_f2 = GameState::from_hands(hands_f2, 1, cfg_f2, false, Some(PlayerId(3))).unwrap();
    // P3 finishes 1st: plays 3♥..A♥ (12 cards), all pass, plays A♠ (13th card), all pass -> P0 free lead?
    // First have P0, P1, P2 shed their non-2s cleanly:
    gs_f2
        .step(Action::Play(combo(&[
            "3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "J♥", "Q♥", "K♥", "A♥",
        ])))
        .unwrap();
    gs_f2.step(Action::Pass).unwrap();
    gs_f2.step(Action::Pass).unwrap();
    gs_f2.step(Action::Pass).unwrap();
    gs_f2.step(Action::Play(combo(&["A♠"]))).unwrap(); // P3 finishes 1st!
    // P0 plays 3♠..K♠? Wait: let P0, P1, P2 pass on A♠ so P0 gets free lead!
    gs_f2.step(Action::Pass).unwrap();
    gs_f2.step(Action::Pass).unwrap();
    gs_f2.step(Action::Pass).unwrap();
    assert_eq!(gs_f2.current_turn(), PlayerId(0));
    // P0 sheds 3♠..K♠ (11) -> P1 beats 3♣..K♣ (11)? Wait: P1 has 12-card straight, P2 has 12-card straight!
    // Let P0 shed 3♠..K♠ (11) -> all pass -> P0 leads 2♠ (leaves [2♣])? No, we want P0 to hold [2♠, 2♣]!
    // Instead: P0 plays 3♠..K♠ (11), P1 passes, P2 passes -> P0 leads 2♠? No, if P0 plays 3♠..K♠ and P1 beats 4♣..A♣ (11), then P2 passes, P0 passes -> P1 leads 3♣ (leaves [2♦]), P2 passes, P0 passes -> P1 stuck on [2♦], passes -> P2 plays 3♦..A♦ (12), P0 passes, P1 passes -> P2 wins with 3♦..A♦ (leaving [2♥])!
    gs_f2
        .step(Action::Play(combo(&[
            "3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠",
        ])))
        .unwrap(); // P0 now holds [2♠, 2♣]
    gs_f2
        .step(Action::Play(combo(&[
            "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "10♣", "J♣", "Q♣", "K♣", "A♣",
        ])))
        .unwrap(); // P1 beats (holds [3♣, 2♦])
    gs_f2.step(Action::Pass).unwrap(); // P2 passes
    gs_f2.step(Action::Pass).unwrap(); // P0 passes
    gs_f2.step(Action::Play(combo(&["3♣"]))).unwrap(); // P1 leads 3♣ (now holds [2♦])
    gs_f2.step(Action::Pass).unwrap(); // P2 passes
    gs_f2.step(Action::Pass).unwrap(); // P0 passes
    // P1 leads with [2♦] -> passes -> P2 gets lead with [3♦..A♦, 2♥]
    gs_f2.step(Action::Pass).unwrap();
    assert_eq!(gs_f2.current_turn(), PlayerId(2));
    gs_f2
        .step(Action::Play(combo(&[
            "3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "10♦", "J♦", "Q♦", "K♦", "A♦",
        ])))
        .unwrap(); // P2 now holds [2♥]
    gs_f2.step(Action::Pass).unwrap();
    gs_f2.step(Action::Pass).unwrap();
    // P2 stuck on [2♥] -> passes -> P0 gets free lead holding [2♠, 2♣]!
    gs_f2.step(Action::Pass).unwrap();
    assert_eq!(gs_f2.current_turn(), PlayerId(0));

    let legal = gs_f2.legal_actions(PlayerId(0));
    assert_eq!(
        legal,
        vec![
            Action::Play(combo(&["2♠"])),
            Action::Play(combo(&["2♣"])),
        ]
    );
    assert_eq!(
        legal_actions_from_view(
            PlayerId(0),
            gs_f2.ai_view(PlayerId(0)).my_hand,
            &gs_f2.ai_view(PlayerId(0)).public
        ),
        legal
    );

    // FUNDAMENTAL INVARIANT: step(Action) MUST succeed iff Action is in legal_actions!
    let mut probe = gs_f2.clone();
    assert_eq!(
        legal.contains(&Action::Pass),
        probe.step(Action::Pass).is_ok(),
        "Engine step(Action::Pass) accepted Pass on free lead with [2♠, 2♣] even though legal_actions omitted Pass!"
    );
}

#[test]
fn qa_nhat_nhi_ba_bet_stuck_on_twos_tie_break_and_demla_12_vs_13_boundary() {
    // 1. NhatNhiBaBet Stuck-on-2s tie-break: (thoi_penalty, len, high_card, distance_from_actor)
    let mut cfg_nh = RuleConfig::default();
    cfg_nh.game_mode = GameMode::NhatNhiBaBet;
    cfg_nh.must_play_3_spades_first_game = false;
    cfg_nh.enable_toi_trang = false;
    cfg_nh.forbid_ending_with_2 = true;

    let hands_nh = [
        cards(&[
            "3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠", "2♠",
        ]),
        cards(&[
            "3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "10♣", "J♣", "Q♣", "K♣", "A♣", "2♦",
        ]),
        cards(&[
            "3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "10♦", "J♦", "Q♦", "K♦", "A♦", "2♥",
        ]),
        cards(&[
            "3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "J♥", "Q♥", "K♥", "A♥", "2♣",
        ]),
    ];
    let mut gs_nh = GameState::from_hands(hands_nh, 1, cfg_nh, false, Some(PlayerId(3))).unwrap();
    // P3 sheds 3♥..A♥ (12 cards), all pass -> P3 plays 2♣? Forbidden! Wait: give P3 2♣ ONLY -> P3 couldn't finish on 2♣!
    // Instead, P0 plays 3♠..A♠, P1 beats 3♣..A♣, P2 beats 3♦..A♦, P3 beats 3♥..A♥ -> all pass? Then all 4 stuck on 2s!
    // Better: let P3 shed 3♥..A♥ (leaving [2♣]?) -> No, with forbid_ending_with_2=true, P3 finishes 1st only on non-2!
    // Let's test 4-player NhatNhiBaBet Stuck-on-2s resolution directly after all 4 shed their 12-straights:
    gs_nh
        .step(Action::Play(combo(&[
            "3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "J♥", "Q♥", "K♥", "A♥",
        ])))
        .unwrap();
    gs_nh.step(Action::Pass).unwrap(); // P0 passes
    gs_nh.step(Action::Pass).unwrap(); // P1 passes
    gs_nh.step(Action::Pass).unwrap(); // P2 passes -> P3 stuck on [2♣] -> passes to P0!
    gs_nh.step(Action::Pass).unwrap();
    gs_nh
        .step(Action::Play(combo(&[
            "3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠",
        ])))
        .unwrap();
    gs_nh
        .step(Action::Play(combo(&[
            "3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "10♣", "J♣", "Q♣", "K♣", "A♣",
        ])))
        .unwrap();
    gs_nh
        .step(Action::Play(combo(&[
            "3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "10♦", "J♦", "Q♦", "K♦", "A♦",
        ])))
        .unwrap();
    gs_nh.step(Action::Pass).unwrap(); // P3
    gs_nh.step(Action::Pass).unwrap(); // P0
    gs_nh.step(Action::Pass).unwrap(); // P1
    // Now P2=[2♥] (thoi 6, hc 51), P3=[2♣] (thoi 3, hc 49), P0=[2♠] (thoi 3, hc 48), P1=[2♦] (thoi 6, hc 50)
    // Order from best to worst: P0 (thoi 3, hc 48) [1st], P3 (thoi 3, hc 49) [2nd], P1 (thoi 6, hc 50) [3rd], P2 (thoi 6, hc 51) [4th/Bét]!
    gs_nh.step(Action::Pass).unwrap(); // P2
    gs_nh.step(Action::Pass).unwrap(); // P3
    gs_nh.step(Action::Pass).unwrap(); // P0
    gs_nh.step(Action::Pass).unwrap(); // P1 -> Terminal!
    assert!(gs_nh.is_terminal());
    assert_eq!(
        gs_nh.public().finished_order,
        vec![PlayerId(0), PlayerId(3), PlayerId(1), PlayerId(2)]
    );
    // 1st(P0): +6 + thoi(2♥=6) = +12; 2nd(P3): +3; 3rd(P1): -3; 4th(P2): -12
    assert_eq!(gs_nh.round_scores(), Some([12, -3, -12, 3]));

    // 2. DemLa 12-card (not Cóng) vs 13-card (Cóng) boundary
    let mut cfg_dl = RuleConfig::default();
    cfg_dl.must_play_3_spades_first_game = false;
    cfg_dl.enable_toi_trang = false;
    let hands_dl = [
        cards(&[
            "3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠", "2♥",
        ]),
        cards(&[
            "3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "10♣", "J♣", "Q♣", "K♣", "A♣", "2♠",
        ]), // P1 will shed 2♠ or 3♣ -> keep 12 cards!
        cards(&[
            "3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "10♦", "J♦", "Q♦", "K♦", "A♦", "2♣",
        ]), // P2 stays at 13 cards (Cóng = 26 + 3 = 29)
        cards(&[
            "3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "J♥", "Q♥", "K♥", "A♥", "2♦",
        ]), // P3 stays at 13 cards (Cóng = 26 + 6 = 32)
    ];
    let mut gs_dl = GameState::from_hands(hands_dl, 1, cfg_dl, false, Some(PlayerId(0))).unwrap();
    gs_dl.step(Action::Play(combo(&["3♠"]))).unwrap();
    gs_dl.step(Action::Play(combo(&["3♣"]))).unwrap(); // P1 drops to 12 cards!
    gs_dl.step(Action::Pass).unwrap();
    gs_dl.step(Action::Pass).unwrap();
    gs_dl.step(Action::Play(combo(&["2♥"]))).unwrap(); // P0 plays 2♥ (11 cards left)
    gs_dl.step(Action::Pass).unwrap(); // P1 passes -> P2 & P3 already passed -> trick closes, P0 leads!
    // P0 leads 4♠..A♠ (11 cards) and wins immediately!
    gs_dl
        .step(Action::Play(combo(&[
            "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠",
        ])))
        .unwrap();
    assert!(gs_dl.is_terminal());
    // P1: 12 cards (NOT Cóng!) + 2♠ (3) = 15
    // P2: 13 cards (Cóng = 26) + 2♣ (3) = 29
    // P3: 13 cards (Cóng = 26) + 2♦ (6) = 32
    // P0: 15 + 29 + 32 = +76
    assert_eq!(gs_dl.round_scores(), Some([76, -15, -29, -32]));
}
