use tienlen_ai::{
    behavior::PlayerBehaviorProfile as Profile,
    decomp::{has_consec_pairs_in_mask, has_quad_in_mask},
    AiConfig, BeliefModel,
    BotArchetype::*,
    MasterAi,
};
use tienlen_core::{
    Action, GameState, PackedMove, PlayerId, RuleConfig, Xoshiro256PlusPlus, TWOS_MASK,
};
fn bomb(h: u64) -> bool {
    has_quad_in_mask(h) || has_consec_pairs_in_mask(h, 3)
}
#[test]
fn fifteen_hoarder_deals() {
    let mut p = Profile {
        games_played: 0,
        pig_hold_tendency: 0.5,
        bomb_trap_tendency: 0.5,
        bluff_pass_rate: 0.5,
        early_tempo_aggression: 0.5,
        combo_break_rate: 0.5,
        endgame_pair_bias: 0.5,
    };
    let mut pigs = [0; 2];
    let mut probes = 0;
    let mut preserve = 0;
    let mut cuts = 0;
    let mut played = 0;
    let mut choices = [0; 2];
    let mut visits = [0u32; 2];
    let mut observed = 0;
    for seed in 1..50000 {
        let mut game = GameState::new(seed, RuleConfig::default(), true, None);
        if game.is_terminal()
            || game.ai_view(PlayerId(0)).my_hand.0 & TWOS_MASK == 0
            || !bomb(game.ai_view(PlayerId(3)).my_hand.0)
        {
            continue;
        }
        let mut opportunity = false;
        while !game.is_terminal() {
            let v = game.ai_view(game.current_turn());
            let s = v.viewer.index();
            if s == 2 && v.public.hand_counts[0] <= 9 && v.public.hand_counts[0] > 0 {
                let params = AiConfig::master(PredatorEV, 1).params;
                let b = BeliefModel::from_view(&v, &params, true);
                let mut adjusted = b.clone();
                p.apply(&mut adjusted, PredatorEV);
                let mut dan = b.clone();
                p.apply(&mut dan, TempoAssassin);
                assert_eq!(dan.log_odds, b.log_odds);
                if p.games_played < 5 {
                    assert_eq!(adjusted.log_odds, b.log_odds);
                } else if b.played_by[0] & TWOS_MASK == 0 && b.unseen_mask & TWOS_MASK != 0 {
                    for c in 0..52 {
                        let ratio =
                            ((adjusted.log_odds[0][c] - b.log_odds[0][c]) * b.gibbs_temp).exp();
                        assert!((0.74999..=1.25001).contains(&ratio));
                    }
                    for (i, model) in [b, adjusted].iter().enumerate() {
                        let mut rng = Xoshiro256PlusPlus::from_seed(seed);
                        for _ in 0..256 {
                            pigs[i] += (model.sample_determinization(&mut rng)[0].0 & TWOS_MASK)
                                .count_ones();
                        }
                    }
                    probes += 256;
                }
            }
            if s == 3 && v.legal_actions.len() > 1 {
                let favorable =
                    |a: Action| p.action_factor(&v, ControlTrap, PackedMove::from_action(a)) > 1.;
                if v.legal_actions.iter().any(|&a| favorable(a))
                    && v.legal_actions.iter().any(|&a| !favorable(a))
                {
                    observed += 1;
                    // Matched streams include the production seed at offset zero.
                    for offset in 0..8 {
                        for arm in 0..2 {
                            let mut bot = MasterAi::for_style(ControlTrap, 0xA1_2026 + offset);
                            if arm == 1 {
                                bot.profile = p;
                            }
                            let (action, stats) = bot.choose_action_with_stats(&v);
                            choices[arm] += usize::from(favorable(action));
                            visits[arm] += stats
                                .root_top_moves
                                .iter()
                                .filter(|e| favorable(e.action))
                                .map(|e| e.visits)
                                .sum::<u32>();
                        }
                    }
                }
                for &a in &v.legal_actions {
                    let m = PackedMove::from_action(a);
                    let f = p.action_factor(&v, ControlTrap, m);
                    assert!((0.75..=1.25).contains(&f));
                    if f > 1. {
                        if m.to_combo().is_some_and(|c| c.is_bomb()) {
                            cuts += 1;
                        } else {
                            assert!(bomb(v.my_hand.0 & !m.mask().0));
                            preserve += 1;
                        }
                    }
                }
            }
            let value = |a: Action| {
                let mask = PackedMove::from_action(a).mask().0;
                if s == 0 && mask & TWOS_MASK != 0 && v.my_hand.len() > 3 {
                    return 1000;
                }
                if s == 3
                    && bomb(v.my_hand.0)
                    && !bomb(v.my_hand.0 & !mask)
                    && !PackedMove::from_action(a)
                        .to_combo()
                        .is_some_and(|c| c.is_bomb())
                {
                    return 800;
                }
                if mask == 0 {
                    500
                } else {
                    mask.trailing_zeros()
                }
            };
            let action = *v.legal_actions.iter().min_by_key(|a| value(**a)).unwrap();
            if s == 0 && v.my_hand.len() > 3 && v.legal_actions.iter().any(|a| value(*a) == 1000) {
                opportunity = true;
            }
            game.step(action).unwrap();
        }
        if opportunity {
            p.pig_hold_tendency = 0.85 * p.pig_hold_tendency + 0.15;
        }
        p.games_played += 1;
        played += 1;
        if played == 15 {
            break;
        }
    }
    println!(
        "games={played} pigs={pigs:?}/{probes} preserve={preserve} cut={cuts} hold={}",
        p.pig_hold_tendency
    );
    println!("An contested={observed} chosen={choices:?} top5 visits={visits:?}");
    assert_eq!(played, 15);
    assert!(observed > 0 && visits[1] > visits[0] && choices[1] >= choices[0]);
    assert!(pigs[1] > pigs[0] && preserve > 0 && cuts > 0);
}

#[test]
fn stop_returns_legal_action() {
    let g = GameState::new(15, RuleConfig::default(), true, None);
    let v = g.ai_view(g.current_turn());
    let mut bot = MasterAi::for_style(PredatorEV, 1);
    bot.set_stop_check(|| true);
    let (action, stats) = bot.choose_action_with_stats(&v);
    assert!(v.legal_actions.contains(&action) && stats.iterations <= 1);
    println!("TT bytes {}", tienlen_ai::endgame::TT_BYTES);
}

/// Independent games with actual Master policies. Replay the same initial
/// deals under both conditions; future states may diverge after a decision.
#[test]
fn master_table_holdout() {
    use tienlen_core::AiAgent;
    let mut count = 0;
    let mut cuts = [0; 2];
    let mut kept = [0; 2];
    let mut eligible = [0; 2];
    let mut opportunities = [0; 2];
    let mut static_choices = [0; 2];
    let mut contested = 0;
    let mut hold = [0.5; 2];
    for seed in 101000..150000 {
        let g = GameState::new(seed, RuleConfig::default(), true, None);
        if g.is_terminal()
            || !bomb(g.ai_view(PlayerId(3)).my_hand.0)
            || g.ai_view(PlayerId(0)).my_hand.0 & TWOS_MASK == 0
        {
            continue;
        }
        for arm in 0..2 {
            let mut game = g.clone();
            let mut bots = [PredatorEV, TempoAssassin, PredatorEV, ControlTrap]
                .map(|s| MasterAi::for_style(s, 0xA1_2026));
            let p = Profile {
                games_played: count,
                pig_hold_tendency: hold[arm],
                bomb_trap_tendency: 0.5,
                combo_break_rate: 0.5,
                early_tempo_aggression: 0.5,
                endgame_pair_bias: 0.5,
                bluff_pass_rate: 0.5,
            };
            if arm == 1 {
                bots[2].profile = p;
                bots[3].profile = p;
            }
            let mut held = 0.;
            let mut offers = 0.;
            while !game.is_terminal() {
                let v = game.ai_view(game.current_turn());
                let s = v.viewer.index();
                let pig = |a: Action| PackedMove::from_action(a).mask().0 & TWOS_MASK != 0;
                let cut = |a: Action| {
                    PackedMove::from_action(a)
                        .to_combo()
                        .is_some_and(|c| c.is_bomb())
                };
                let action = if s == 0 {
                    let a = *v
                        .legal_actions
                        .iter()
                        .min_by_key(|&&m| {
                            let h = PackedMove::from_action(m).mask().0;
                            (pig(m) && v.my_hand.len() > 3, h == 0, h.trailing_zeros())
                        })
                        .unwrap();
                    if v.my_hand.len() > 3 && v.legal_actions.iter().any(|&a| pig(a)) {
                        offers += 1.;
                        if !pig(a) {
                            held += 1.;
                        }
                    }
                    a
                } else {
                    bots[s].choose_action(&v)
                };
                if s == 3 && bomb(v.my_hand.0) && v.legal_actions.len() > 1 && count >= 5 {
                    let favorable = |a: Action| {
                        p.action_factor(&v, ControlTrap, PackedMove::from_action(a)) > 1.
                    };
                    if arm == 0
                        && v.legal_actions.iter().any(|&a| favorable(a))
                        && v.legal_actions.iter().any(|&a| !favorable(a))
                    {
                        let mut alt = MasterAi::for_style(ControlTrap, 0xA1_2026);
                        alt.profile = p;
                        static_choices[0] += usize::from(favorable(action));
                        static_choices[1] += usize::from(favorable(alt.choose_action(&v)));
                        contested += 1;
                    }
                    if v.public
                        .current_trick
                        .is_some_and(|t| t.combo.mask.0 & TWOS_MASK != 0)
                        && v.legal_actions.iter().any(|&a| cut(a))
                    {
                        opportunities[arm] += 1;
                        cuts[arm] += usize::from(cut(action));
                    } else if v.public.hand_counts[0] > 0 {
                        eligible[arm] += 1;
                        kept[arm] += usize::from(bomb(
                            v.my_hand.0 & !PackedMove::from_action(action).mask().0,
                        ));
                    }
                }
                game.step(action).unwrap();
            }
            if offers > 0. {
                hold[arm] = 0.85 * hold[arm] + 0.15 * held / offers;
            }
        }
        count += 1;
        if count == 15 {
            break;
        }
    }
    println!("holdout deals {count} hold {hold:?}, cut {cuts:?}/{opportunities:?}, preserve {kept:?}/{eligible:?}, static {static_choices:?}/{contested}");
    assert_eq!(count, 15);
    assert!(contested > 0 && hold.iter().all(|h| *h > 0.7));
}
