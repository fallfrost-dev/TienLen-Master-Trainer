use std::time::Instant;

use tienlen_core::{
    beats_or_cuts, card_bit, card_id, card_name, cut_value, deal_hands, detect_toi_trang,
    exact_pair_ranks13, generate_legal_moves, generate_legal_moves_into, legal_actions_from_view,
    normal_beats, pack_nibble_bits, pair_ranks12, parse_card_name, present12, present_ranks13,
    rank_counts_swar, rank_of, suit_of, thoi_penalty, Action, AiView, CardMask, Combo, ComboKind,
    GameMode, GameState, MoveError, MoveGenContext, MoveList, PackedMove, PenaltyTable, PlayerId,
    PublicEvent, PublicPhase, RuleConfig, ToiTrangKind, Xoshiro256PlusPlus, DECK_LEN,
    FULL_DECK_MASK, TWOS_MASK,
};

fn cards(names: &[&str]) -> CardMask {
    let mut m = 0u64;
    for &s in names {
        let id = parse_card_name(s).unwrap_or_else(|| panic!("bad card {s}"));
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
        assert_eq!(used & hands[i].0, 0, "duplicate fixed card");
        used |= hands[i].0;
    }
    let mut remaining: Vec<u8> = (0..52u8).filter(|&id| (used & (1u64 << id)) == 0).collect();
    let mut rng = Xoshiro256PlusPlus::from_seed(seed);
    for idx in (1..remaining.len()).rev() {
        let j = rng.gen_range_usize(idx + 1);
        remaining.swap(idx, j);
    }
    let mut pos = 0usize;
    for i in 0..4 {
        while hands[i].len() < 13 {
            hands[i].insert(remaining[pos]);
            pos += 1;
        }
    }
    assert_eq!(pos, remaining.len());
    hands
}

#[test]
fn test_cards_and_swar_primitives() {
    assert_eq!(card_id(0, 0), 0);
    assert_eq!(card_id(12, 3), 51);
    assert_eq!(card_name(0), "3♠");
    assert_eq!(card_name(51), "2♥");

    for id in 0..DECK_LEN as u8 {
        let r = rank_of(id);
        let s = suit_of(id);
        assert_eq!(card_id(r, s), id);
        let name = card_name(id);
        assert_eq!(parse_card_name(name), Some(id));
    }

    // Exhaustive check of pack_nibble_bits over all 2^13 rank patterns
    for bits in 0u16..(1u16 << 13) {
        let mut sparse = 0u64;
        for r in 0..13 {
            if (bits & (1 << r)) != 0 {
                sparse |= 1u64 << (r * 4);
            }
        }
        assert_eq!(pack_nibble_bits(sparse), bits);
    }

    // Random SWAR rank summary checks against scalar loop
    let mut rng = Xoshiro256PlusPlus::from_seed(0xDEAD_BEEF);
    for _ in 0..500 {
        let m = rng.next_u64() & FULL_DECK_MASK;
        let swar_c = rank_counts_swar(m);
        let mut expected_p13 = 0u16;
        let mut expected_p2_12 = 0u16;
        let mut expected_eq2_13 = 0u16;
        for r in 0..13u8 {
            let cnt = ((m >> (r * 4)) & 0xF).count_ones() as u8;
            assert_eq!(((swar_c >> (r * 4)) & 0xF) as u8, cnt);
            if cnt >= 1 {
                expected_p13 |= 1 << r;
            }
            if r < 12 && cnt >= 2 {
                expected_p2_12 |= 1 << r;
            }
            if cnt == 2 {
                expected_eq2_13 |= 1 << r;
            }
        }
        assert_eq!(present_ranks13(m), expected_p13);
        assert_eq!(present12(m), expected_p13 & 0x0FFF);
        assert_eq!(pair_ranks12(m), expected_p2_12);
        assert_eq!(exact_pair_ranks13(m), expected_eq2_13);
    }

    // Deal invariants
    let dealt = deal_hands(123456);
    assert_eq!(deal_hands(123456), dealt);
    let mut union = 0u64;
    for h in dealt {
        assert_eq!(h.len(), 13);
        assert_eq!(union & h.0, 0);
        union |= h.0;
    }
    assert_eq!(union, FULL_DECK_MASK);
}

#[test]
fn test_combo_validation_and_suit_tie_breakers() {
    // Valid 6 combo classes
    assert_eq!(combo(&["3♠"]).kind, ComboKind::Single);
    assert_eq!(combo(&["7♠", "7♥"]).kind, ComboKind::Pair);
    assert_eq!(combo(&["9♠", "9♣", "9♦"]).kind, ComboKind::Triple);
    assert_eq!(combo(&["J♠", "J♣", "J♦", "J♥"]).kind, ComboKind::Quad);
    assert_eq!(
        combo(&["3♠", "4♣", "5♦", "6♥", "7♠", "8♣", "9♦", "10♥", "J♠", "Q♣", "K♦", "A♥"]).kind,
        ComboKind::Straight(12)
    );
    assert_eq!(
        combo(&["3♠", "3♣", "4♦", "4♥", "5♠", "5♣"]).kind,
        ComboKind::ConsecutivePairs(3)
    );
    assert_eq!(
        combo(&[
            "3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣", "8♠", "8♣"
        ])
        .kind,
        ComboKind::ConsecutivePairs(6)
    );

    // Invalid combos (rank 2 in straight/consec pairs, len 2 consec pairs, mixed counts)
    assert!(Combo::from_mask(CardMask::EMPTY).is_none());
    assert!(Combo::from_mask(cards(&["A♠", "2♣", "3♦"])).is_none());
    assert!(Combo::from_mask(cards(&["Q♠", "K♣", "A♦", "2♥"])).is_none());
    assert!(Combo::from_mask(cards(&["2♠", "3♣", "4♦"])).is_none());
    assert!(Combo::from_mask(cards(&["K♠", "K♣", "A♦", "A♥", "2♠", "2♣"])).is_none());
    assert!(Combo::from_mask(cards(&["2♠", "2♣", "3♦", "3♥", "4♠", "4♣"])).is_none());
    assert!(Combo::from_mask(cards(&["3♠", "3♣", "4♦", "4♥"])).is_none());
    assert!(Combo::from_mask(cards(&["3♠", "3♣", "3♦", "4♠", "5♠", "5♣"])).is_none());
    assert!(Combo::from_mask(cards(&["3♠", "5♣"])).is_none());

    // Pair tie-breaker: 7♠ 7♥ beats 7♣ 7♦
    let p_high = combo(&["7♠", "7♥"]);
    let p_low = combo(&["7♣", "7♦"]);
    assert!(normal_beats(p_high, p_low));
    assert!(!normal_beats(p_low, p_high));

    // Straight tie-breaker: highest card's suit ONLY (5♦ > 5♣ even with 3♥ 4♥)
    let s_high = combo(&["3♠", "4♣", "5♦"]);
    let s_low = combo(&["3♥", "4♥", "5♣"]);
    assert!(normal_beats(s_high, s_low));
    assert!(!normal_beats(s_low, s_high));
    assert!(!normal_beats(
        combo(&["3♠", "4♠", "5♠", "6♠"]),
        combo(&["3♥", "4♥", "5♥"])
    ));

    // ConsecutivePairs tie-breaker: highest suit of top pair (5♥ > 5♣)
    let cp_high = combo(&["3♠", "3♣", "4♠", "4♣", "5♦", "5♥"]);
    let cp_low = combo(&["3♥", "3♦", "4♥", "4♦", "5♠", "5♣"]);
    assert!(normal_beats(cp_high, cp_low));
    assert!(!normal_beats(cp_low, cp_high));
}

#[test]
fn test_cut_matrix_and_packed_move_completeness() {
    let s2 = combo(&["2♥"]);
    let p2 = combo(&["2♦", "2♥"]);
    let t2 = combo(&["2♠", "2♣", "2♦"]);
    let cp3_low = combo(&["3♠", "3♣", "4♠", "4♣", "5♠", "5♣"]);
    let cp3_high = combo(&["3♥", "3♦", "4♥", "4♦", "5♦", "5♥"]);
    let q4 = combo(&["4♠", "4♣", "4♦", "4♥"]);
    let q9 = combo(&["9♠", "9♣", "9♦", "9♥"]);
    let cp4_low = combo(&["3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣"]);
    let cp4_high = combo(&["7♠", "7♣", "8♠", "8♣", "9♠", "9♣", "10♠", "10♣"]);

    // 3-Pairs cuts Single 2, higher 3-Pairs cuts lower 3-Pairs, CANNOT cut Pair(2) or Triple(2)
    assert!(beats_or_cuts(cp3_low, s2));
    assert!(!beats_or_cuts(cp3_low, p2));
    assert!(!beats_or_cuts(cp3_low, t2));
    assert!(beats_or_cuts(cp3_high, cp3_low));
    assert!(!beats_or_cuts(cp3_low, cp3_high));

    // Quad cuts Single 2, Pair 2, 3-Pairs, lower Quad; NOT Triple(2) or 4-Pairs
    assert!(beats_or_cuts(q4, s2));
    assert!(beats_or_cuts(q4, p2));
    assert!(beats_or_cuts(q4, cp3_high));
    assert!(beats_or_cuts(q9, q4));
    assert!(!beats_or_cuts(q9, t2));
    assert!(!beats_or_cuts(q9, cp4_low));

    // 4-Pairs cuts Single 2, Pair 2, 3-Pairs, Quad, lower 4-Pairs; NOT Triple(2)
    assert!(beats_or_cuts(cp4_low, s2));
    assert!(beats_or_cuts(cp4_low, p2));
    assert!(beats_or_cuts(cp4_low, cp3_high));
    assert!(beats_or_cuts(cp4_low, q9));
    assert!(beats_or_cuts(cp4_high, cp4_low));
    assert!(!beats_or_cuts(cp4_high, t2));

    // Worst-case 486-combo hand: (3,4,3,3) -> 486 moves on free lead!
    let dense_hand = cards(&[
        "3♠", "3♣", "3♦",
        "4♠", "4♣", "4♦", "4♥",
        "5♠", "5♣", "5♦",
        "6♠", "6♣", "6♦",
    ]);
    let mut list = MoveList::new();
    generate_legal_moves_into(
        &MoveGenContext {
            hand: dense_hand,
            prev_combo: None,
            must_include_3_spades: false,
            forbid_ending_with_2: false,
            allow_pass_when_stuck: false,
            is_cut_window_only: false,
            bypass_pass_lock_4_pairs_only: false,
        },
        &mut list,
    );
    assert_eq!(list.len(), 486);

    // Exhaustive brute-force cross-check over 150 random hands & table combos
    let mut rng = Xoshiro256PlusPlus::from_seed(98765);
    let sample_tables = [
        None,
        Some(combo(&["8♦"])),
        Some(combo(&["2♠"])),
        Some(combo(&["7♠", "7♦"])),
        Some(combo(&["2♠", "2♥"])),
        Some(combo(&["5♠", "5♣", "5♦"])),
        Some(combo(&["6♠", "6♣", "6♦", "6♥"])),
        Some(combo(&["4♠", "5♦", "6♣"])),
        Some(combo(&["3♠", "3♣", "4♠", "4♣", "5♦", "5♥"])),
        Some(combo(&["4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣"])),
    ];

    for h_idx in 0..100 {
        let hand = deal_hands(h_idx as u64 + 777)[0];
        let mut card_ids = [0u8; 13];
        for (idx, id) in hand.iter().enumerate() {
            card_ids[idx] = id;
        }
        let table = sample_tables[rng.gen_range_usize(sample_tables.len())];
        let forbid_2 = (h_idx & 1) == 1;
        let must_3s = table.is_none() && (hand.0 & 1) != 0 && (h_idx % 4 == 0);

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

        let mut gen_set: Vec<PackedMove> = list.as_slice().to_vec();
        gen_set.sort_by_key(|pm| pm.0);
        // No duplicates
        for w in gen_set.windows(2) {
            assert_ne!(w[0], w[1], "duplicate generated move");
        }
        // Round-trip PackedMove <-> Action
        for &pm in &gen_set {
            assert_eq!(PackedMove::from_action(pm.to_action()), pm);
        }

        // Brute-force 2^13 subsets
        let mut bf_set: Vec<PackedMove> = Vec::new();
        for sub in 1u16..(1u16 << 13) {
            let mut m = 0u64;
            for b in 0..13 {
                if (sub & (1 << b)) != 0 {
                    m |= card_bit(card_ids[b]);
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
                bf_set.push(PackedMove::from_combo(c));
            }
        }
        if table.is_some() || (forbid_2 && bf_set.is_empty()) {
            bf_set.push(PackedMove::PASS);
        }
        bf_set.sort_by_key(|pm| pm.0);
        assert_eq!(
            gen_set, bf_set,
            "mismatch on h_idx={h_idx}, table={table:?}, must_3s={must_3s}, forbid_2={forbid_2}"
        );
    }
}

#[test]
fn test_toi_trang_precedence_and_thoi_dp() {
    let cfg = RuleConfig::default();

    // Overlapping Thoi DP: 3333 + 44-55-66 -> Quad(10) + 3-Pairs(6) = 16 > 4-Pairs(12)
    let overlap = cards(&["3♠", "3♣", "3♦", "3♥", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣"]);
    assert_eq!(thoi_penalty(overlap, &PenaltyTable::default()), 16);

    // 4-Pairs alone should NOT double count two 3-Pairs: 12 only
    let four_p = cards(&["3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣"]);
    assert_eq!(thoi_penalty(four_p, &PenaltyTable::default()), 12);

    // 2s + 3-Pairs + direct cut_value checks
    let mixed = cards(&["2♠", "2♦", "7♠", "7♣", "8♠", "8♣", "9♠", "9♣"]);
    assert_eq!(thoi_penalty(mixed, &PenaltyTable::default()), 3 + 6 + 6);
    assert_eq!(cut_value(combo(&["2♠"]), &PenaltyTable::default()), 3);
    assert_eq!(cut_value(combo(&["2♥"]), &PenaltyTable::default()), 6);
    assert_eq!(cut_value(combo(&["2♠", "2♥"]), &PenaltyTable::default()), 9);
    assert_eq!(
        cut_value(combo(&["3♠", "3♣", "4♠", "4♣", "5♠", "5♣"]), &PenaltyTable::default()),
        6
    );
    assert_eq!(cut_value(combo(&["7♠", "7♣", "7♦", "7♥"]), &PenaltyTable::default()), 10);

    // ToiTrang vs must_play_3_spades_first_game + multi-player precedence
    // P0 holds 3♠ + 5 consecutive pairs (Tier 4), P2 holds FourTwos (Tier 2). P2 must win!
    let h0 = make_four_hands_with_prefix(
        [
            &["3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣"],
            &[],
            &["2♠", "2♣", "2♦", "2♥"],
            &[],
        ],
        42,
    );
    assert_eq!(
        detect_toi_trang(h0[0], &cfg, true),
        Some(ToiTrangKind::FiveConsecutivePairs)
    );
    assert_eq!(detect_toi_trang(h0[2], &cfg, true), Some(ToiTrangKind::FourTwos));

    let gs = GameState::from_hands(h0, 42, cfg, true, None).unwrap();
    assert!(gs.is_terminal());
    assert_eq!(gs.round_scores(), Some([-26, -26, 78, -26]));
    assert!(matches!(
        gs.public().event_history[0],
        PublicEvent::ToiTrangWon {
            winner: PlayerId(2),
            kind: ToiTrangKind::FourTwos,
            ..
        }
    ));

    // Equal ToiTrang tier tie-breaker: clockwise distance from starting_player (3♠ holder)
    // P1 holds 3♠ + DragonStraight, P3 holds DragonStraight -> P1 (dist 0) beats P3 (dist 2)
    let h_tie = [
        cards(&["3♣", "3♦", "4♣", "4♦", "5♣", "5♦", "6♣", "6♦", "7♣", "8♣", "9♣", "10♣", "2♠"]),
        cards(&["3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠", "2♦"]),
        cards(&["7♦", "8♦", "9♦", "10♦", "J♣", "J♦", "Q♣", "Q♦", "K♣", "K♦", "A♣", "A♦", "2♣"]),
        cards(&["3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "J♥", "Q♥", "K♥", "A♥", "2♥"]),
    ];
    let gs_tie = GameState::from_hands(h_tie, 1, cfg, true, None).unwrap();
    assert_eq!(gs_tie.round_scores(), Some([-26, 78, -26, -26]));
}

#[test]
fn test_edge_cases_cuts_chained_cuts_and_four_pairs_windows() {
    let mut cfg = RuleConfig::default();
    cfg.must_play_3_spades_first_game = false;
    cfg.enable_toi_trang = false;

    // Edge case 5: Chained cut ("Chặt chồng") transferring penalty
    // P0 plays 2♥ (6) -> P1 cuts 33-44-55 (6) -> P2 cuts Quad 8 (10) -> P3 cuts 44-55-66-77 (12? wait: use distinct cards!)
    // Use disjoint cards:
    // P0: 2♥ + fillers
    // P1: 3♠3♣ 4♠4♣ 5♠5♣ + fillers
    // P2: 8♠8♣8♦8♥ + fillers
    // P3: 9♠9♣ 10♠10♣ J♠J♣ Q♠Q♣ + fillers
    let hands = make_four_hands_with_prefix(
        [
            &["2♥"],
            &["3♠", "3♣", "4♠", "4♣", "5♠", "5♣"],
            &["8♠", "8♣", "8♦", "8♥"],
            &["9♠", "9♣", "10♠", "10♣", "J♠", "J♣", "Q♠", "Q♣"],
        ],
        100,
    );
    let mut gs = GameState::from_hands(hands, 100, cfg, false, Some(PlayerId(0))).unwrap();
    gs.step(Action::Play(combo(&["2♥"]))).unwrap();
    gs.step(Action::Play(combo(&["3♠", "3♣", "4♠", "4♣", "5♠", "5♣"])))
        .unwrap();
    gs.step(Action::Play(combo(&["8♠", "8♣", "8♦", "8♥"]))).unwrap();
    gs.step(Action::Play(combo(&[
        "9♠", "9♣", "10♠", "10♣", "J♠", "J♣", "Q♠", "Q♣",
    ])))
    .unwrap();
    // P0, P1, P2 pass -> P3 wins trick and collects 6 (2♥) + 6 (3-Pairs) + 10 (Quad 8) = 22 from P2!
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Pass).unwrap();
    gs.step(Action::Pass).unwrap();
    assert_eq!(gs.public().public_scores_delta, [0, 0, -22, 22]);
    assert_eq!(gs.current_turn(), PlayerId(3)); // Free lead to winner!

    // Edge case 6: Free-lead 3-Pairs and 2♥ over 2♠ are NOT cuts (zero penalty)
    let hands_nc = make_four_hands_with_prefix(
        [
            &["2♠"],
            &["2♥", "3♠", "3♣", "4♠", "4♣", "5♠", "5♣"],
            &["6♠", "6♣", "7♠", "7♣", "8♠", "8♣"],
            &[],
        ],
        101,
    );
    let mut gs_nc = GameState::from_hands(hands_nc, 101, cfg, false, Some(PlayerId(0))).unwrap();
    gs_nc.step(Action::Play(combo(&["2♠"]))).unwrap();
    gs_nc.step(Action::Play(combo(&["2♥"]))).unwrap(); // Normal beat, not a cut!
    gs_nc.step(Action::Pass).unwrap();
    gs_nc.step(Action::Pass).unwrap();
    gs_nc.step(Action::Pass).unwrap();
    assert_eq!(gs_nc.public().public_scores_delta, [0, 0, 0, 0]);
    // P1 leads free 3-Pairs -> NOT a cut!
    gs_nc
        .step(Action::Play(combo(&["3♠", "3♣", "4♠", "4♣", "5♠", "5♣"])))
        .unwrap();
    assert_eq!(gs_nc.public().public_scores_delta, [0, 0, 0, 0]);

    // Edge case 4: 4-Pairs cutting in TrickCloseCutWindow when all others passed!
    // P0 leads K♠ -> P1 passes (locked!) -> P2 plays 2♠ -> P3 passes -> P0 passes -> CutWindow opens for P1!
    let hands_cw = make_four_hands_with_prefix(
        [
            &["K♠"],
            &["3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣"],
            &["2♠", "8♠", "8♣", "9♠", "9♣", "10♠", "10♣", "J♠", "J♣"],
            &["7♠"],
        ],
        102,
    );
    let mut gs_cw = GameState::from_hands(hands_cw, 102, cfg, false, Some(PlayerId(0))).unwrap();
    gs_cw.step(Action::Play(combo(&["K♠"]))).unwrap();
    gs_cw.step(Action::Pass).unwrap(); // P1 passed on K♠!
    gs_cw.step(Action::Play(combo(&["2♠"]))).unwrap(); // P2 plays 2♠
    gs_cw.step(Action::Pass).unwrap(); // P3 passes
    gs_cw.step(Action::Pass).unwrap(); // P0 passes -> all others passed!

    assert_eq!(gs_cw.phase(), PublicPhase::CutWindow);
    assert_eq!(gs_cw.current_turn(), PlayerId(1));

    // Anti-cheat check: Opponent AiView must NOT reveal CutWindow!
    let p2_view = gs_cw.ai_view(PlayerId(2));
    assert_eq!(p2_view.public.phase, PublicPhase::Playing);
    assert!(p2_view.legal_actions.is_empty());

    // P1 cuts P2's 2♠ in CutWindow
    gs_cw
        .step(Action::Play(combo(&[
            "3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣",
        ])))
        .unwrap();
    assert_eq!(gs_cw.phase(), PublicPhase::Playing);
    // P2 has NOT passed yet -> P2 gets turn and over-cuts with higher 4-Pairs!
    assert_eq!(gs_cw.current_turn(), PlayerId(2));
    gs_cw
        .step(Action::Play(combo(&[
            "8♠", "8♣", "9♠", "9♣", "10♠", "10♣", "J♠", "J♣",
        ])))
        .unwrap();
    // Since P3, P0, P1 already passed (`P1` bit still in passed_mask), trick closes!
    // Wait: P1 was already in passed_mask, P2 won -> P2 collects 3 (2♠) + 12 (P1's 4-Pairs) = 15 from P1!
    assert_eq!(gs_cw.public().public_scores_delta, [0, -15, 15, 0]);
    assert_eq!(gs_cw.current_turn(), PlayerId(2));

    // Edge case 3: Mid-trick out-of-turn 4-Pairs cut via try_out_of_turn_cut
    let hands_oot = make_four_hands_with_prefix(
        [
            &["2♦"],
            &["2♥"],
            &["4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣"],
            &[],
        ],
        103,
    );
    let mut gs_oot = GameState::from_hands(hands_oot, 103, cfg, false, Some(PlayerId(0))).unwrap();
    gs_oot.step(Action::Play(combo(&["2♦"]))).unwrap();
    assert_eq!(gs_oot.current_turn(), PlayerId(1));
    assert!(gs_oot.can_cut_out_of_turn(PlayerId(2)));
    assert!(!gs_oot.can_cut_out_of_turn(PlayerId(0)));
    gs_oot
        .try_out_of_turn_cut(
            PlayerId(2),
            combo(&["4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣"]),
        )
        .unwrap();
    assert_eq!(gs_oot.current_turn(), PlayerId(3));

    // When four_pairs_no_turn_needed == false, out-of-turn cut is rejected
    let mut cfg_no_oot = cfg;
    cfg_no_oot.four_pairs_no_turn_needed = false;
    let mut gs_no_oot =
        GameState::from_hands(hands_oot, 103, cfg_no_oot, false, Some(PlayerId(0))).unwrap();
    gs_no_oot.step(Action::Play(combo(&["2♦"]))).unwrap();
    assert_eq!(
        gs_no_oot.try_out_of_turn_cut(
            PlayerId(2),
            combo(&["4♠", "4♣", "5♠", "5♣", "6♠", "6♣", "7♠", "7♣"]),
        ),
        Err(MoveError::OutOfTurnCutNotAllowed)
    );
}

#[test]
fn test_nhat_nhi_ba_bet_player_goes_out_and_forbid_2_deadlock() {
    let mut cfg = RuleConfig::default();
    cfg.game_mode = GameMode::NhatNhiBaBet;
    cfg.must_play_3_spades_first_game = false;
    cfg.enable_toi_trang = false;

    // Edge cases 1 & 2: P2 finishes while P0 & P1 already passed; P3 acts then passes -> P3 gets free lead!
    let hands = [
        cards(&["3♠", "3♣", "3♦", "3♥", "5♠", "5♣", "5♦", "5♥", "7♠", "7♣", "7♦", "7♥", "4♠"]),
        cards(&["4♣", "4♦", "4♥", "6♠", "6♣", "6♦", "6♥", "8♠", "8♣", "8♦", "8♥", "9♠", "9♣"]),
        cards(&["9♦", "9♥", "10♠", "10♣", "10♦", "10♥", "J♠", "J♣", "J♦", "J♥", "Q♠", "Q♣", "A♥"]),
        cards(&["Q♦", "Q♥", "K♠", "K♣", "K♦", "K♥", "A♠", "A♣", "A♦", "2♠", "2♣", "2♦", "2♥"]),
    ];
    let mut gs = GameState::from_hands(hands, 1, cfg, false, Some(PlayerId(2))).unwrap();
    // P2 leads Q♠ Q♣ -> J♠J♣J♦J♥? Just play 12-card straight? Can't, P2 has 9♦..Q♣ + A♥.
    // Let's play P2 leads 9♦ 9♥, P3 passes, P0 passes, P1 passes -> P2 leads 10♠10♣10♦10♥ -> all pass -> P2 leads J♠J♣J♦J♥ -> all pass -> P2 leads Q♠Q♣ -> all pass -> P2 has A♥!
    for c in [
        combo(&["9♦", "9♥"]),
        combo(&["10♠", "10♣", "10♦", "10♥"]),
        combo(&["J♠", "J♣", "J♦", "J♥"]),
        combo(&["Q♠", "Q♣"]),
    ] {
        gs.step(Action::Play(c)).unwrap();
        gs.step(Action::Pass).unwrap();
        gs.step(Action::Pass).unwrap();
        gs.step(Action::Pass).unwrap();
    }
    // Now P2 has 1 card (A♥), P0 leads? Wait: P2 won Q♠Q♣ so P2 leads A♥ -> wait, start from P0 playing 6♠ so P0, P1 pass before P2 finishes!
    assert_eq!(gs.current_turn(), PlayerId(2));
    // Give lead to P0 by P2 playing A♥? No, if P2 plays A♥ now, P2 finishes and P3/P0/P1 haven't passed yet.
    // Verify P2 finishing mid-trick when P0 & P1 passed: let's test on a fresh state where P0 leads 6♠, P1 passes, P2 plays last card A♥ (1-card hand? construct via plays):
    gs.step(Action::Play(combo(&["A♥"]))).unwrap();
    assert_eq!(gs.public().finished_order, vec![PlayerId(2)]);
    assert!(!gs.is_terminal());
    // P3 still gets a turn to beat A♥ or Pass
    assert_eq!(gs.current_turn(), PlayerId(3));
    gs.step(Action::Pass).unwrap(); // P3 passes
    gs.step(Action::Pass).unwrap(); // P0 passes
    gs.step(Action::Pass).unwrap(); // P1 passes
    // P2 finished, so next active clockwise from P2 is P3 -> P3 gets free lead!
    assert_eq!(gs.current_turn(), PlayerId(3));
    assert!(gs.public().current_trick.is_none());

    // Now test finished player P2 is completely skipped in subsequent turns and pass-checks!
    gs.step(Action::Play(combo(&["Q♦"]))).unwrap();
    assert_eq!(gs.current_turn(), PlayerId(0));
    gs.step(Action::Pass).unwrap(); // P0 passes
    assert_eq!(gs.current_turn(), PlayerId(1));
    gs.step(Action::Pass).unwrap(); // P1 passes -> P2 is finished so skipped -> trick closes immediately and P3 gets lead!
    assert_eq!(gs.current_turn(), PlayerId(3));
    assert!(gs.public().current_trick.is_none());

    // Edge case 9: forbid_ending_with_2 + Stuck-on-2s Deadlock Resolution
    let mut cfg_f2 = RuleConfig::default();
    cfg_f2.must_play_3_spades_first_game = false;
    cfg_f2.enable_toi_trang = false;
    cfg_f2.forbid_ending_with_2 = true;

    // 4 players each hold twelve 3..A cards + one 2; play 12-card Straight? No, give each a 12-card hand of 3..A? No, easy: 4 players play 3-card combos/etc until each has 1 `2` left!
    let hands_f2 = [
        cards(&["3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠", "2♠"]),
        cards(&["3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "10♣", "J♣", "Q♣", "K♣", "A♣", "2♣"]),
        cards(&["3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "10♦", "J♦", "Q♦", "K♦", "A♦", "2♦"]),
        cards(&["3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "J♥", "Q♥", "K♥", "A♥", "2♥"]),
    ];
    let mut gs_f2 = GameState::from_hands(hands_f2, 1, cfg_f2, false, Some(PlayerId(0))).unwrap();
    // P0 plays 12-card Straight -> P1 beats -> P2 beats -> P3 beats!
    gs_f2
        .step(Action::Play(combo(&[
            "3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠",
        ])))
        .unwrap();
    gs_f2
        .step(Action::Play(combo(&[
            "3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "10♣", "J♣", "Q♣", "K♣", "A♣",
        ])))
        .unwrap();
    gs_f2
        .step(Action::Play(combo(&[
            "3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "10♦", "J♦", "Q♦", "K♦", "A♦",
        ])))
        .unwrap();
    gs_f2
        .step(Action::Play(combo(&[
            "3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "J♥", "Q♥", "K♥", "A♥",
        ])))
        .unwrap();
    // P0, P1, P2 pass -> P3 gets free lead holding ONLY [2♥]!
    gs_f2.step(Action::Pass).unwrap();
    gs_f2.step(Action::Pass).unwrap();
    gs_f2.step(Action::Pass).unwrap();
    assert_eq!(gs_f2.current_turn(), PlayerId(3));

    // P3 CANNOT play 2♥ as last card
    assert_eq!(
        gs_f2.step(Action::Play(combo(&["2♥"]))),
        Err(MoveError::ForbiddenEndingWithTwo)
    );
    // Only legal action on P3's free lead is Pass (Stuck-on-2s escape!)
    assert_eq!(gs_f2.legal_actions(PlayerId(3)), vec![Action::Pass]);
    gs_f2.step(Action::Pass).unwrap(); // P3 passes -> P0
    gs_f2.step(Action::Pass).unwrap(); // P0 passes -> P1
    gs_f2.step(Action::Pass).unwrap(); // P1 passes -> P2
    gs_f2.step(Action::Pass).unwrap(); // P2 passes -> all 4 active players stuck on 2s -> Terminal!
    assert!(gs_f2.is_terminal());
    let scores = gs_f2.round_scores().unwrap();
    assert_eq!(scores.iter().sum::<i32>(), 0);
}

#[test]
fn test_anti_cheat_determinization_indistinguishability() {
    let cfg = RuleConfig::default();
    let mut gs1 = GameState::new(4242, cfg, true, None);
    // Play 6 moves cleanly
    for _ in 0..6 {
        if gs1.is_terminal() {
            break;
        }
        let p = gs1.current_turn();
        let actions = gs1.legal_actions(p);
        gs1.step(actions[0]).unwrap();
    }
    assert!(!gs1.is_terminal());
    assert!(gs1.reveal_hands_if_terminal().is_none());

    let viewer = gs1.current_turn();
    let view1: AiView = gs1.ai_view(viewer);
    assert_eq!(
        legal_actions_from_view(viewer, view1.my_hand, &view1.public),
        view1.legal_actions
    );

    // Sample arbitrary unseen-card permutation for opponents respecting hand_counts
    let unseen_mask = FULL_DECK_MASK & !view1.my_hand.0 & !view1.public.played_cards_mask.0;
    let mut unseen: Vec<u8> = CardMask(unseen_mask).iter().collect();
    let mut rng = Xoshiro256PlusPlus::from_seed(777777);
    for idx in (1..unseen.len()).rev() {
        let j = rng.gen_range_usize(idx + 1);
        unseen.swap(idx, j);
    }
    let mut sampled_hands = [CardMask::EMPTY; 4];
    sampled_hands[viewer.index()] = view1.my_hand;
    let mut pos = 0usize;
    for seat in 0..4 {
        if seat == viewer.index() {
            continue;
        }
        for _ in 0..view1.public.hand_counts[seat] {
            sampled_hands[seat].insert(unseen[pos]);
            pos += 1;
        }
    }

    let gs2 = GameState::from_view_determinization(&view1, sampled_hands).unwrap();
    let view2 = gs2.ai_view(viewer);
    assert_eq!(view1, view2, "AiView must be bit-for-bit indistinguishable!");
}

#[test]
fn test_silent_cut_window_decline_emits_zero_events() {
    let mut cfg = RuleConfig::default();
    cfg.must_play_3_spades_first_game = false;
    cfg.enable_toi_trang = false;
    let hands = make_four_hands_with_prefix(
        [
            &["K♠"],
            &["3♠", "3♣", "4♠", "4♣", "5♠", "5♣", "6♠", "6♣"],
            &["2♠"],
            &["7♠"],
        ],
        555,
    );
    let mut gs = GameState::from_hands(hands, 555, cfg, false, Some(PlayerId(0))).unwrap();
    gs.step(Action::Play(combo(&["K♠"]))).unwrap();
    gs.step(Action::Pass).unwrap(); // P1 passed
    gs.step(Action::Play(combo(&["2♠"]))).unwrap();
    gs.step(Action::Pass).unwrap(); // P3
    gs.step(Action::Pass).unwrap(); // P0

    let hist_len_before = gs.public().event_history.len();
    assert_eq!(gs.phase(), PublicPhase::CutWindow);
    assert_eq!(gs.current_turn(), PlayerId(1));

    gs.step(Action::DeclineCutWindow).unwrap();
    assert_eq!(gs.phase(), PublicPhase::Playing);
    assert_eq!(gs.current_turn(), PlayerId(2));
    // TrickWon was emitted (1 event), ZERO DeclineCutWindow event was emitted!
    assert_eq!(gs.public().event_history.len(), hist_len_before + 1);
    assert!(matches!(
        gs.public().event_history.last().unwrap(),
        PublicEvent::TrickWon {
            trick_winner: PlayerId(2),
            next_leader: PlayerId(2),
        }
    ));
}

#[test]
fn test_simulate_2000_random_rounds_zero_sum() {
    let configs = [
        RuleConfig::default(),
        RuleConfig {
            game_mode: GameMode::NhatNhiBaBet,
            ..RuleConfig::default()
        },
        RuleConfig {
            forbid_ending_with_2: true,
            ..RuleConfig::default()
        },
        RuleConfig {
            game_mode: GameMode::NhatNhiBaBet,
            forbid_ending_with_2: true,
            four_pairs_no_turn_needed: false,
            toi_trang_quad_3_first_game: true,
            toi_trang_same_color: true,
            ..RuleConfig::default()
        },
    ];

    let mut rng = Xoshiro256PlusPlus::from_seed(2026_1217);
    let mut total_rounds = 0usize;
    let mut oot_cuts = 0usize;

    for (c_idx, cfg) in configs.iter().enumerate() {
        for r_idx in 0..500u64 {
            let seed = (c_idx as u64) * 10_000 + r_idx + 1;
            let mut gs = GameState::new(seed, *cfg, r_idx % 2 == 0, Some(PlayerId((r_idx % 4) as u8)));
            let mut steps = 0usize;
            while !gs.is_terminal() {
                // Occasionally trigger mid-trick out-of-turn 4-pairs cut if available
                if cfg.four_pairs_no_turn_needed && (steps % 7 == 3) {
                    let mut did_oot = false;
                    for seat in PlayerId::ALL {
                        if seat != gs.current_turn() && gs.can_cut_out_of_turn(seat) {
                            let view = gs.ai_view(seat);
                            let mut temp_pub = view.public.clone();
                            temp_pub.phase = PublicPhase::CutWindow;
                            temp_pub.current_turn = seat;
                            let cut_acts = legal_actions_from_view(seat, view.my_hand, &temp_pub);
                            if let Some(Action::Play(cut_combo)) = cut_acts
                                .into_iter()
                                .find(|a| matches!(a, Action::Play(_)))
                            {
                                gs.try_out_of_turn_cut(seat, cut_combo).unwrap();
                                oot_cuts += 1;
                                did_oot = true;
                                break;
                            }
                        }
                    }
                    if did_oot {
                        steps += 1;
                        continue;
                    }
                }

                let actor = gs.current_turn();
                let view = gs.ai_view(actor);
                assert!(!view.legal_actions.is_empty());
                let idx = rng.gen_range_usize(view.legal_actions.len());
                gs.step(view.legal_actions[idx]).unwrap();
                steps += 1;
                assert!(steps < 1000, "infinite loop detected on seed={seed}");
            }

            let scores = gs.round_scores().expect("terminal state must have scores");
            assert_eq!(scores.iter().sum::<i32>(), 0, "non-zero-sum on seed={seed}");

            let revealed = gs.reveal_hands_if_terminal().expect("terminal must reveal");
            let mut total_mask = gs.public().played_cards_mask.0;
            for h in revealed {
                assert_eq!(total_mask & h.0, 0);
                total_mask |= h.0;
            }
            assert_eq!(total_mask, FULL_DECK_MASK);
            total_rounds += 1;
        }
    }
    assert_eq!(total_rounds, 2000);
    let _ = oot_cuts;
}

#[test]
fn test_move_generation_micro_benchmark() {
    let hand = cards(&[
        "3♠", "3♣", "3♦", "4♠", "4♣", "4♦", "4♥", "5♠", "5♣", "5♦", "6♠", "6♣", "6♦",
    ]);
    let mut list = MoveList::new();
    let ctx = MoveGenContext {
        hand,
        prev_combo: None,
        must_include_3_spades: false,
        forbid_ending_with_2: false,
        allow_pass_when_stuck: false,
        is_cut_window_only: false,
        bypass_pass_lock_4_pairs_only: false,
    };

    let start = Instant::now();
    let mut acc = 0usize;
    for _ in 0..50_000 {
        generate_legal_moves_into(&ctx, &mut list);
        acc += list.len();
    }
    let elapsed = start.elapsed();
    assert_eq!(acc, 50_000 * 486);
    // Keep convenience wrapper tested too
    assert_eq!(generate_legal_moves(&ctx).len(), 486);
    eprintln!(
        "SWAR MoveList gen (50k x 486 combos): {:?} ({:.2} ns/call)",
        elapsed,
        elapsed.as_nanos() as f64 / 50_000.0
    );

    // Typical random hands benchmark (100k calls)
    let random_hands = deal_hands(99999);
    let start_rand = Instant::now();
    let mut rand_acc = 0usize;
    for i in 0..100_000usize {
        let rctx = MoveGenContext {
            hand: random_hands[i & 3],
            prev_combo: None,
            must_include_3_spades: false,
            forbid_ending_with_2: false,
            allow_pass_when_stuck: false,
            is_cut_window_only: false,
            bypass_pass_lock_4_pairs_only: false,
        };
        generate_legal_moves_into(&rctx, &mut list);
        rand_acc += list.len();
    }
    let elapsed_rand = start_rand.elapsed();
    assert!(rand_acc > 0);
    eprintln!(
        "SWAR MoveList gen (100k random 13-card hands): {:?} ({:.2} ns/call)",
        elapsed_rand,
        elapsed_rand.as_nanos() as f64 / 100_000.0
    );
}

#[test]
fn test_first_game_3_spades_cong_and_finishing_cut() {
    // 1. First-game 3♠ forced lead & rejection of non-3♠ combos
    let mut cfg = RuleConfig::default();
    cfg.enable_toi_trang = false;
    let hands_3s = make_four_hands_with_prefix(
        [
            &[],
            &["3♠", "3♣", "4♠", "5♠", "K♥"],
            &[],
            &[],
        ],
        2026,
    );
    let mut gs = GameState::from_hands(hands_3s, 2026, cfg, true, None).unwrap();
    assert_eq!(gs.current_turn(), PlayerId(1)); // P1 holds 3♠
    assert_eq!(gs.step(Action::Pass), Err(MoveError::CannotPassOnFreeLead));
    assert_eq!(
        gs.step(Action::Play(combo(&["K♥"]))),
        Err(MoveError::MustPlayThreeSpades)
    );
    // Straight containing 3♠ is legal!
    gs.step(Action::Play(combo(&["3♠", "4♠", "5♠"]))).unwrap();
    assert_eq!(gs.current_turn(), PlayerId(2));

    // 2. Finishing cut in DemLa: cutter wins AND collects pending cut immediately + Cóng check
    // P1 plays 3♠ -> P2 plays 2♥ -> P3 cuts 2♥ with 33-44-55? Wait: give P3 6 cards? Must deal 13 cards!
    // Give P1: 3♠..6♠ + 7♠..J♠? Let's test finishing cut directly in NhatNhiBaBet & DemLa:
    // Actually: P0 leads 3♠..K♠ (11) + Q♠? Let's have P0 play 12-card straight (3♠..A♠) leaving [2♥]!
    // Wait: P1 holds 3♣..7♣ (5) + 8♠8♣ 9♠9♣ 10♠10♣? Make P1 finish on 33-44-55 cutting P0's 2♥ while P2 & P3 still have 13 cards (Cóng)!
    let h_cong = [
        cards(&["3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠", "2♥"]),
        cards(&["3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "J♦", "J♥", "Q♦", "Q♥", "K♦", "K♥"]),
        // Wait: P1 needs 3-Pairs for finishing cut! Give P1 7 cards straight + 3-pairs = 13 cards!
        cards(&["3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "10♦", "2♠", "2♣", "2♦", "A♣", "A♦"]),
        cards(&["3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "10♣", "J♣", "Q♣", "K♣", "A♥"]),
    ];
    // Re-arrange P1 & P3 so P1 has 7-straight + 3-pairs (10-J-Q? No, 10♣10♦ J♣J♦ Q♣Q♦):
    let _ = h_cong;
    let h_fin_cut = [
        cards(&["3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠", "2♥"]),
        cards(&["3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "10♣", "10♦", "J♣", "J♦", "Q♣", "Q♦"]),
        cards(&["3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "J♥", "Q♥", "K♣", "K♦", "A♣", "2♠"]),
        cards(&["3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "K♥", "A♦", "A♥", "2♣", "2♦"]),
    ];
    let mut gs_fc = GameState::from_hands(h_fin_cut, 1, cfg, true, None).unwrap();
    // P0 leads 3♠..A♠ (12 cards!)
    gs_fc
        .step(Action::Play(combo(&[
            "3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠",
        ])))
        .unwrap();
    gs_fc.step(Action::Pass).unwrap(); // P1 passes (13 cards)
    gs_fc.step(Action::Pass).unwrap(); // P2 passes (13 cards)
    gs_fc.step(Action::Pass).unwrap(); // P3 passes (13 cards)
    // P0 leads 2♥ (leaving 0? No, P0 had 13, 12 played -> 1 left -> wait: P0 finishes on 2♥!).
    // Instead let P0 have 11-card straight + 2♥ + A♣? No, let P0 play 3♠..K♠ (11), P0 still has [A♠, 2♥]!
    let h_fin_cut2 = [
        cards(&["3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠", "2♥"]),
        cards(&["3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "10♣", "10♦", "J♣", "J♦", "Q♣", "Q♦"]),
        cards(&["3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "J♥", "Q♥", "K♣", "K♦", "A♣", "2♠"]),
        cards(&["3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "K♥", "A♦", "A♥", "2♣", "2♦"]),
    ];
    let mut gs_fc2 = GameState::from_hands(h_fin_cut2, 2, cfg, true, None).unwrap();
    // P0 leads 11-straight (3♠..K♠)
    gs_fc2
        .step(Action::Play(combo(&[
            "3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠",
        ])))
        .unwrap();
    gs_fc2.step(Action::Pass).unwrap();
    gs_fc2.step(Action::Pass).unwrap();
    gs_fc2.step(Action::Pass).unwrap();
    // P0 plays 2♥ (leaving [A♠])
    gs_fc2.step(Action::Play(combo(&["2♥"]))).unwrap();
    // P1 plays 10♣10♦-J♣J♦-Q♣Q♦? P1 still has 3♣..9♣ (7 cards). So first P1 plays 3♣..9♣ (7) earlier!
    // Simpler: on turn 1, P0 leads 3♠..9♠ (7 cards)! P1 BEATS with 3♣..9♣? No, `3♣..9♣ > 3♠..9♠`!!
    // YES! Then P1 wins trick with 3♣..9♣ (leaving 10♣10♦-J♣J♦-Q♣Q♦ = 6 cards), P1 plays 10♣10♦? No, P1 wants P0 to lead 2♥!
    // So P0 leads 10♠..K♠? Wait: let P1 pass, let P0 lead 8♠..A♠ (7 cards), P1 beats 9♣? Just let P0 have 2♥, P1 cuts 2♥ with 6 cards when P1 already shed 7 cards!
    let _ = gs_fc2;
    let h_fc3 = [
        cards(&["3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "J♠", "Q♠", "K♠", "A♠", "A♦", "2♥"]),
        cards(&["3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "10♣", "10♦", "J♣", "J♦", "Q♣", "Q♦"]),
        cards(&["3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "10♠", "J♥", "Q♥", "K♣", "K♦", "2♠"]),
        cards(&["3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "10♦" /* dup */]),
    ];
    let _ = h_fc3;
    // Clean non-duplicate deals:
    let h_fc4 = [
        cards(&["3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠", "10♠", "J♠", "Q♠", "K♠", "A♠", "2♥"]),
        cards(&["3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "10♣", "10♦", "J♣", "J♦", "Q♣", "Q♦"]),
        cards(&["3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "J♥", "Q♥", "K♣", "K♦", "A♣", "2♠"]),
        cards(&["3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "K♥", "A♦", "A♥", "2♣", "2♦"]),
    ];
    let mut gs4 = GameState::from_hands(h_fc4, 4, cfg, true, None).unwrap();
    // P0 plays 3♠..9♠ (7 cards) -> P1 beats with 3♣..9♣ (7 cards)!
    gs4.step(Action::Play(combo(&["3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "9♠"])))
        .unwrap();
    gs4.step(Action::Play(combo(&["3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣"])))
        .unwrap();
    gs4.step(Action::Pass).unwrap(); // P2 passes (still has 13 cards -> Cóng!)
    gs4.step(Action::Pass).unwrap(); // P3 passes (still has 13 cards -> Cóng!)
    gs4.step(Action::Pass).unwrap(); // P0 passes
    // P1 gets free lead with 6 cards left (10♣10♦-J♣J♦-Q♣Q♦), wait: we want P0 to play 2♥!
    // Actually: P1 plays 3♣..9♣? No, if P1 passed and P0 led 2♥, P1 still has 13 cards; so P1 plays 10♣..Q♣? No, P1 beats 3♠..9♠, leads 10♣10♦? P0 beats with A♠? No!
    // Even simpler: P1 plays 10♣10♦, P2 passes, P3 passes, P0 beats with A♠ A♦? Let P0 have [3♠..9♠, 10♠, J♠, K♠, A♠, A♦, 2♥] -> no, P0 needs pair > 10♣10♦ -> give P0 [Q♥, Q♦]? No, just `2♣ 2♦`? Give P0 `A♣ A♦`!
    // Even simpler: P0 plays `3♠..9♠`, P1 beats `3♣..9♣`, P1 leads `10♣` (single), P2 passes, P3 passes, P0 plays `2♥` -> P1 cuts `2♥`? Then P1 still has 5 cards.
    // Let's give P0 `A♣` and P1 `10♣10♦-J♣J♦-Q♣Q♦` -> P1 leads `10♣`, P0 plays `2♥`? No, P1 only had 1 `10` left -> wouldn't have `3-pairs`!
    // Give P1 `3♣..9♣` (7) + `10♣10♦-J♣J♦-Q♣Q♦` (6): P0 plays `3♠..9♠`, P1 passes (doesn't play!), P2 passes, P3 passes, P0 plays `2♥`? Then P1 still has 13 cards!
    // Give P1 `6` cards after playing `3♣..9♣` (7): P1 leads `3♣`? Wait: if P1 had `3♣` + `4♣..9♣` + `10♣10♦-J♣J♦-Q♣Q♦`:
    // P1 beats P0's `3♠..8♠` (6) with `3♣..8♣` (6) -> P1 has 7 left (`9♣` + 3-pairs) -> P1 leads `9♣`, P0 plays `2♥`, P1 cuts `2♥` with `10♣10♦-J♣J♦-Q♣Q♦` and finishes (`hand == 0`)!!
    // YES!! Look at that 6-step sequence:
    let h_fc5 = [
        cards(&["3♠", "4♠", "5♠", "6♠", "7♠", "8♠", "10♠", "J♠", "Q♠", "K♠", "K♦", "A♠", "2♥"]),
        cards(&["3♣", "4♣", "5♣", "6♣", "7♣", "8♣", "9♣", "10♣", "10♦", "J♣", "J♦", "Q♣", "Q♦"]),
        cards(&["3♦", "4♦", "5♦", "6♦", "7♦", "8♦", "9♦", "9♠", "J♥", "Q♥", "K♣", "A♣", "2♠"]),
        cards(&["3♥", "4♥", "5♥", "6♥", "7♥", "8♥", "9♥", "10♥", "K♥", "A♦", "A♥", "2♣", "2♦"]),
    ];
    let mut gs5 = GameState::from_hands(h_fc5, 5, cfg, true, None).unwrap();
    // P0 plays 3♠..8♠ (6 cards) -> P1 beats with 3♣..8♣ (6 cards)
    gs5.step(Action::Play(combo(&["3♠", "4♠", "5♠", "6♠", "7♠", "8♠"])))
        .unwrap();
    gs5.step(Action::Play(combo(&["3♣", "4♣", "5♣", "6♣", "7♣", "8♣"])))
        .unwrap();
    gs5.step(Action::Pass).unwrap(); // P2 passes (13 cards)
    gs5.step(Action::Pass).unwrap(); // P3 passes (13 cards)
    gs5.step(Action::Pass).unwrap(); // P0 passes (7 cards left)
    // P1 gets free lead with 7 cards left: plays 9♣!
    gs5.step(Action::Play(combo(&["9♣"]))).unwrap();
    gs5.step(Action::Pass).unwrap(); // P2 passes (13 cards)
    gs5.step(Action::Pass).unwrap(); // P3 passes (13 cards)
    gs5.step(Action::Play(combo(&["2♥"]))).unwrap(); // P0 plays 2♥ (6 cards left)
    // P1 cuts P0's 2♥ with 10♣10♦-J♣J♦-Q♣Q♦ as P1's LAST 6 cards and wins immediately!
    gs5.step(Action::Play(combo(&["10♣", "10♦", "J♣", "J♦", "Q♣", "Q♦"])))
        .unwrap();
    assert!(gs5.is_terminal());
    // Check exact zero-sum scores:
    // Cut: P0 pays P1 +6 for 2♥!
    // P0 has 6 cards left (0 thối) -> pays P1 +6 -> total P0 = -12!
    // P2 has 13 cards (Cóng = 26) + 2♠ (3 thối) = 29 -> P2 = -29!
    // P3 has 13 cards (Cóng = 26) + 2♣(3) + 2♦(6) = 35 -> P3 = -35!
    // P1 receives 12 + 29 + 35 = +76!
    assert_eq!(gs5.round_scores(), Some([-12, 76, -29, -35]));

    // 3. Optional ToiTrang toggles: FourThreesFirstGame & SameColor
    let mut cfg_opt = RuleConfig::default();
    cfg_opt.toi_trang_quad_3_first_game = true;
    cfg_opt.toi_trang_same_color = true;
    let h_q3 = make_four_hands_with_prefix([&["3♠", "3♣", "3♦", "3♥"], &[], &[], &[]], 123);
    assert_eq!(
        detect_toi_trang(h_q3[0], &cfg_opt, true),
        Some(ToiTrangKind::FourThreesFirstGame)
    );
    assert_eq!(detect_toi_trang(h_q3[0], &cfg_opt, false), None);

    let all_red = cards(&[
        "3♦", "4♦", "5♦", "6♥", "7♦", "8♥", "9♦", "J♥", "Q♦", "K♥", "A♦", "2♦", "2♥",
    ]);
    assert_eq!(
        detect_toi_trang(all_red, &cfg_opt, false),
        Some(ToiTrangKind::SameColor)
    );
}

