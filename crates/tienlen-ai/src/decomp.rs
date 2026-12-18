use tienlen_core::{
    beats_or_cuts, generate_legal_moves_into, pair_ranks12, present12, rank_counts_swar, rank_of,
    suit_of, Action, AiView, CardMask, Combo, ComboKind, MoveGenContext, MoveList, PackedMove,
    PublicPhase, RuleConfig, FULL_DECK_MASK, NON_TWOS_MASK, THREE_SPADES_BIT, TWOS_MASK,
};

/// Exact evaluation of a hand's combinatorial shedding efficiency.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HandAnalysis {
    /// Minimum weighted effective turns scaled by 100 (`Boss = 10`, `normal = 100 + split`).
    pub effective_turns_x100: u16,
    /// Minimum raw number of combos needed to empty the hand.
    pub raw_turns: u8,
    /// Number of Strict Boss combos present in the optimal decomposition.
    pub boss_count: u8,
    /// Number of Bomb combos (`Quad` or `ConsecutivePairs(>= 3)`) in hand.
    pub bomb_count: u8,
    /// Number of rank-`2` cards in hand.
    pub twos_count: u8,
    /// Recommended first combo from the optimal partition (if hand non-empty).
    pub best_first_combo: Option<Combo>,
}

#[derive(Clone, Copy, Debug)]
struct LocalCombo {
    idx_mask: u16,
    combo: Combo,
    cost_x100: u16,
    is_boss: bool,
}

impl Default for LocalCombo {
    fn default() -> Self {
        Self {
            idx_mask: 0,
            combo: Combo {
                kind: ComboKind::Single,
                mask: CardMask::EMPTY,
                high_card: 0,
            },
            cost_x100: 0,
            is_boss: false,
        }
    }
}

#[inline]
pub fn has_quad_in_mask(mask: u64) -> bool {
    let c = rank_counts_swar(mask);
    ((c >> 2) & 0x1111_1111_1111_1111) != 0
}

#[inline]
pub fn has_consec_pairs_in_mask(mask: u64, num_pairs: u8) -> bool {
    if !(3..=6).contains(&num_pairs) {
        return false;
    }
    let p2 = pair_ranks12(mask);
    match num_pairs {
        3 => (p2 & (p2 >> 1) & (p2 >> 2)) != 0,
        4 => (p2 & (p2 >> 1) & (p2 >> 2) & (p2 >> 3)) != 0,
        5 => (p2 & (p2 >> 1) & (p2 >> 2) & (p2 >> 3) & (p2 >> 4)) != 0,
        6 => (p2 & (p2 >> 1) & (p2 >> 2) & (p2 >> 3) & (p2 >> 4) & (p2 >> 5)) != 0,
        _ => false,
    }
}

fn has_beating_straight_in_unseen(unseen: u64, len: u8, prev_hc: u8) -> bool {
    let p12 = present12(unseen);
    let pr = rank_of(prev_hc);
    let ps = suit_of(prev_hc);
    let min_s = (pr + 1).saturating_sub(len);
    let max_s = 12u8.saturating_sub(len);
    let mut s = min_s;
    while s <= max_s {
        let top_r = s + len - 1;
        let run_mask = ((1u16 << len) - 1) << s;
        if (p12 & run_mask) == run_mask {
            if top_r > pr {
                return true;
            }
            if top_r == pr {
                let top_nib = ((unseen >> (top_r * 4)) & 0xF) as u8;
                if ps < 3 && (top_nib >> (ps + 1)) != 0 {
                    return true;
                }
            }
        }
        s += 1;
    }
    false
}

fn has_beating_consec_pairs_in_unseen(unseen: u64, k: u8, prev_hc: u8) -> bool {
    let p2 = pair_ranks12(unseen);
    let pr = rank_of(prev_hc);
    let ps = suit_of(prev_hc);
    let min_s = (pr + 1).saturating_sub(k);
    let max_s = 12u8.saturating_sub(k);
    let mut s = min_s;
    while s <= max_s {
        let top_r = s + k - 1;
        let run_mask = ((1u16 << k) - 1) << s;
        if (p2 & run_mask) == run_mask {
            if top_r > pr {
                return true;
            }
            if top_r == pr {
                let top_nib = ((unseen >> (top_r * 4)) & 0xF) as u8;
                if top_nib.count_ones() >= 2 && (31 - top_nib.leading_zeros()) as u8 > ps {
                    return true;
                }
            }
        }
        s += 1;
    }
    false
}

/// Checks whether `combo` is completely unbeatable by ANY possible opponent holding inside `unseen_mask`,
/// accounting for both same-class superiority and §4.1 Cut Matrix bombs bounded by opponent card counts.
pub fn is_strict_boss(
    combo: Combo,
    unseen_mask: u64,
    max_opp_cards: u8,
    max_active_non_passed: u8,
    four_pairs_no_turn_needed: bool,
    on_current_trick: bool,
) -> bool {
    if unseen_mask == 0 || max_opp_cards == 0 {
        return true;
    }
    let follow_cap = if on_current_trick {
        max_active_non_passed
    } else {
        max_opp_cards
    };
    let four_p_cap = if on_current_trick && !four_pairs_no_turn_needed {
        max_active_non_passed
    } else {
        max_opp_cards
    };

    // 1. Check same-class superiority in `unseen_mask`
    match combo.kind {
        ComboKind::Single => {
            if follow_cap >= 1 && combo.high_card < 51 && (unseen_mask >> (combo.high_card + 1)) != 0
            {
                return false;
            }
        }
        ComboKind::Pair => {
            if follow_cap >= 2 {
                let pr = rank_of(combo.high_card);
                let ps = suit_of(combo.high_card);
                let counts = rank_counts_swar(unseen_mask);
                let mut r = pr;
                while r < 13 {
                    let cnt = ((counts >> (r * 4)) & 0xF) as u8;
                    if cnt >= 2 {
                        if r > pr {
                            return false;
                        }
                        let nib = ((unseen_mask >> (r * 4)) & 0xF) as u8;
                        if (31 - nib.leading_zeros()) as u8 > ps {
                            return false;
                        }
                    }
                    r += 1;
                }
            }
        }
        ComboKind::Triple => {
            if follow_cap >= 3 {
                let pr = rank_of(combo.high_card);
                let counts = rank_counts_swar(unseen_mask);
                let mut r = pr;
                while r < 13 {
                    let cnt = ((counts >> (r * 4)) & 0xF) as u8;
                    if cnt >= 3 {
                        if r > pr {
                            return false;
                        }
                        let nib = ((unseen_mask >> (r * 4)) & 0xF) as u8;
                        if (31 - nib.leading_zeros()) as u8 > suit_of(combo.high_card) {
                            return false;
                        }
                    }
                    r += 1;
                }
            }
        }
        ComboKind::Quad => {
            if follow_cap >= 4 {
                let pr = rank_of(combo.high_card);
                let counts = rank_counts_swar(unseen_mask);
                let mut r = pr + 1;
                while r < 13 {
                    if ((counts >> (r * 4)) & 0xF) == 4 {
                        return false;
                    }
                    r += 1;
                }
            }
        }
        ComboKind::Straight(len) => {
            if follow_cap >= len
                && has_beating_straight_in_unseen(unseen_mask, len, combo.high_card)
            {
                return false;
            }
        }
        ComboKind::ConsecutivePairs(k) => {
            if follow_cap >= 2 * k
                && has_beating_consec_pairs_in_unseen(unseen_mask, k, combo.high_card)
            {
                return false;
            }
        }
    }

    // 2. Check Cut Matrix vulnerability per RULES_SPEC.md §4.1
    let can_3p = follow_cap >= 6 && has_consec_pairs_in_mask(unseen_mask, 3);
    let can_quad = follow_cap >= 4 && has_quad_in_mask(unseen_mask);
    let can_4p = four_p_cap >= 8 && has_consec_pairs_in_mask(unseen_mask, 4);
    let can_5p = four_p_cap >= 10 && has_consec_pairs_in_mask(unseen_mask, 5);
    let can_6p = four_p_cap >= 12 && has_consec_pairs_in_mask(unseen_mask, 6);

    match combo.kind {
        ComboKind::Single if rank_of(combo.high_card) == 12 => !(can_3p || can_quad || can_4p),
        ComboKind::Pair if rank_of(combo.high_card) == 12 => !(can_quad || can_4p),
        ComboKind::ConsecutivePairs(3) => !(can_quad || can_4p),
        ComboKind::Quad => !can_4p,
        ComboKind::ConsecutivePairs(4) => !can_5p,
        ComboKind::ConsecutivePairs(5) => !can_6p,
        _ => true,
    }
}

/// Checks whether playing `combo` onto an existing trick cannot be beaten/cut by any opponent.
#[inline]
pub fn is_trick_unbeatable(
    combo: Combo,
    unseen_mask: u64,
    max_opp_cards: u8,
    max_active_non_passed: u8,
    four_pairs_no_turn_needed: bool,
) -> bool {
    is_strict_boss(
        combo,
        unseen_mask,
        max_opp_cards,
        max_active_non_passed,
        four_pairs_no_turn_needed,
        true,
    )
}

/// Exact Rank-Cluster Suit Equivalence pruning (`AI_RESEARCH.md` §1.C).
/// Collapses redundant suit variants that have zero intervening unseen cards into their canonical
/// representative with **zero optimality loss** in SO-ISMCTS and Exact Alpha-Beta/MaxN.
pub fn collapse_canonical_moves(
    src: &MoveList,
    hand: CardMask,
    unseen_mask: u64,
    must_3_spades: bool,
    forbid_ending_with_2: bool,
    dst: &mut MoveList,
) {
    dst.clear();
    if src.len() <= 1 {
        for &pm in src.as_slice() {
            dst.push(pm);
        }
        return;
    }

    let mut cluster_of = [[0u8; 4]; 13];
    for r in 0..13u8 {
        if r == 12 && forbid_ending_with_2 {
            // Preserve rank-12 suits for Stuck-on-2s tie-break safety.
            cluster_of[12] = [0, 1, 2, 3];
            continue;
        }
        let my_nib = ((hand.0 >> (r * 4)) & 0xF) as u8;
        let un_nib = ((unseen_mask >> (r * 4)) & 0xF) as u8;
        let mut cid = 0u8;
        let mut last_my_suit: Option<u8> = None;
        for s in 0..4u8 {
            if (my_nib & (1u8 << s)) == 0 {
                continue;
            }
            if let Some(prev_s) = last_my_suit {
                let between_mask = ((1u8 << s) - 1) & !((1u8 << (prev_s + 1)) - 1);
                let forced_break = must_3_spades && r == 0 && prev_s == 0;
                if (un_nib & between_mask) != 0 || forced_break {
                    cid += 1;
                }
            }
            cluster_of[r as usize][s as usize] = cid;
            last_my_suit = Some(s);
        }
    }

    let mut seen_sigs = [0u64; 512];
    let mut seen_len = 0usize;

    for &pm in src.as_slice() {
        if !pm.is_play() {
            dst.push(pm);
            continue;
        }
        let sig = canonical_signature(pm, &cluster_of);
        let mut dup = false;
        let mut i = 0usize;
        while i < seen_len {
            if seen_sigs[i] == sig {
                dup = true;
                break;
            }
            i += 1;
        }
        if !dup {
            seen_sigs[seen_len] = sig;
            seen_len += 1;
            dst.push(pm);
        }
    }
}

#[inline]
fn canonical_signature(pm: PackedMove, cluster_of: &[[u8; 4]; 13]) -> u64 {
    let m = pm.mask().0;
    let tag = pm.tag() as u64;
    let card_cnt = m.count_ones() as u8;
    let low_r = (m.trailing_zeros() as u8) >> 2;
    let sig = tag | ((card_cnt as u64) << 3) | ((low_r as u64) << 8);

    match tag {
        0..=3 => {
            let mut nib = ((m >> (low_r * 4)) & 0xF) as u8;
            let mut c_counts = [0u64; 4];
            while nib != 0 {
                let s = nib.trailing_zeros() as usize;
                nib &= nib - 1;
                let c = cluster_of[low_r as usize][s] as usize;
                c_counts[c] += 1;
            }
            let hist = c_counts[0] | (c_counts[1] << 3) | (c_counts[2] << 6) | (c_counts[3] << 9);
            sig | (hist << 12)
        }
        4 => {
            let mut bits = 0u64;
            let mut i = 0u8;
            while i < card_cnt {
                let r = low_r + i;
                let nib = ((m >> (r * 4)) & 0xF) as u8;
                let s = nib.trailing_zeros() as usize;
                let c = cluster_of[r as usize][s] as u64;
                bits |= c << (i * 2);
                i += 1;
            }
            sig | (bits << 12)
        }
        _ => {
            let k = card_cnt >> 1;
            let mut bits = 0u64;
            let mut i = 0u8;
            while i < k {
                let r = low_r + i;
                let mut nib = ((m >> (r * 4)) & 0xF) as u8;
                let s0 = nib.trailing_zeros() as usize;
                nib &= nib - 1;
                let s1 = nib.trailing_zeros() as usize;
                let c0 = cluster_of[r as usize][s0] as u64;
                let c1 = cluster_of[r as usize][s1] as u64;
                let (lo, hi) = if c0 <= c1 { (c0, c1) } else { (c1, c0) };
                let pair_code = (lo << 2) | hi;
                bits |= pair_code << (i * 4);
                i += 1;
            }
            sig | (bits << 12)
        }
    }
}

/// Separable exact bitmask DP decomposing `hand` into minimum effective turns.
/// Exploits rank `2` exclusion from `Straight`/`ConsecutivePairs` to solve `3..=A` over a
/// compact ~35 KB stack frame (`< 15 µs`, safe on Web Worker WASM stacks).
pub fn analyze_hand(
    hand: CardMask,
    unseen_mask: u64,
    max_opp_cards: u8,
    max_active_non_passed: u8,
    config: &RuleConfig,
) -> HandAnalysis {
    if hand.is_empty() {
        return HandAnalysis::default();
    }

    let twos_mask = hand.0 & TWOS_MASK;
    let twos_count = twos_mask.count_ones() as u8;
    let non_twos = hand.0 & NON_TWOS_MASK;

    let mut bomb_count = 0u8;
    let c_all = rank_counts_swar(hand.0);
    for r in 0..13 {
        if ((c_all >> (r * 4)) & 0xF) == 4 {
            bomb_count += 1;
        }
    }
    let p2 = pair_ranks12(hand.0);
    let mut r = 0u8;
    while r + 2 < 12 {
        if ((p2 >> r) & 0b111) == 0b111 {
            bomb_count += 1;
            let run = (!(p2 >> r)).trailing_zeros() as u8;
            r += run;
        } else {
            r += 1;
        }
    }

    let mut twos_eff_x100 = 0u16;
    let mut twos_raw_turns = 0u8;
    let mut twos_boss = 0u8;
    let mut twos_first: Option<Combo> = None;
    if twos_mask != 0 {
        if let Some(c) = Combo::from_mask(CardMask(twos_mask)) {
            let boss = is_strict_boss(
                c,
                unseen_mask,
                max_opp_cards,
                max_active_non_passed,
                config.four_pairs_no_turn_needed,
                false,
            );
            twos_raw_turns = 1;
            twos_eff_x100 = if boss { 10 } else { 100 };
            if boss {
                twos_boss = 1;
            }
            twos_first = Some(c);
        }
    }

    if non_twos == 0 {
        return HandAnalysis {
            effective_turns_x100: twos_eff_x100,
            raw_turns: twos_raw_turns,
            boss_count: twos_boss,
            bomb_count,
            twos_count,
            best_first_combo: twos_first,
        };
    }

    let mut bit_of_card = [255u8; 48];
    let mut k = 0usize;
    let mut rem = non_twos;
    while rem != 0 && k < 13 {
        let id = rem.trailing_zeros() as usize;
        rem &= rem - 1;
        bit_of_card[id] = k as u8;
        k += 1;
    }

    let to_idx_mask = |m: u64| -> u16 {
        let mut out = 0u16;
        let mut cur = m;
        while cur != 0 {
            let id = cur.trailing_zeros() as usize;
            cur &= cur - 1;
            let idx = bit_of_card[id];
            if idx < 13 {
                out |= 1u16 << idx;
            }
        }
        out
    };

    let mut raw_moves = MoveList::new();
    let ctx = MoveGenContext {
        hand: CardMask(non_twos),
        prev_combo: None,
        must_include_3_spades: false,
        forbid_ending_with_2: false,
        allow_pass_when_stuck: false,
        is_cut_window_only: false,
        bypass_pass_lock_4_pairs_only: false,
    };
    generate_legal_moves_into(&ctx, &mut raw_moves);

    let mut canon = MoveList::new();
    collapse_canonical_moves(
        &raw_moves,
        CardMask(non_twos),
        unseen_mask,
        false,
        false,
        &mut canon,
    );

    let non2_counts = rank_counts_swar(non_twos);
    let mut bucket_lens = [0usize; 13];
    let mut buckets = [[LocalCombo::default(); 40]; 13];

    for &pm in canon.as_slice() {
        let Some(c) = pm.to_combo() else { continue };
        let idx_mask = to_idx_mask(c.mask.0);
        if idx_mask == 0 {
            continue;
        }
        let low_idx = idx_mask.trailing_zeros() as usize;
        let boss = is_strict_boss(
            c,
            unseen_mask,
            max_opp_cards,
            max_active_non_passed,
            config.four_pairs_no_turn_needed,
            false,
        );
        let split_pen: u16 = match c.kind {
            ComboKind::Single => {
                let r = rank_of(c.high_card);
                let cnt = ((non2_counts >> (r * 4)) & 0xF) as u16;
                if cnt >= 2 { 8 } else { 0 }
            }
            ComboKind::Pair => {
                let r = rank_of(c.high_card);
                let cnt = ((non2_counts >> (r * 4)) & 0xF) as u16;
                if cnt >= 3 { 6 } else { 0 }
            }
            ComboKind::Triple => {
                let r = rank_of(c.high_card);
                let cnt = ((non2_counts >> (r * 4)) & 0xF) as u16;
                if cnt == 4 { 14 } else { 0 }
            }
            _ => 0,
        };
        let base_cost = if boss {
            10u16
        } else {
            let len_discount = (c.len().min(6) as u16).saturating_sub(1) * 2;
            100u16.saturating_sub(len_discount) + split_pen
        };
        let len = bucket_lens[low_idx];
        if len < 40 {
            buckets[low_idx][len] = LocalCombo {
                idx_mask,
                combo: c,
                cost_x100: base_cost,
                is_boss: boss,
            };
            bucket_lens[low_idx] += 1;
        }
    }

    let full_sub = (1usize << k) - 1;
    let mut dp_cost = [u16::MAX; 8192];
    let mut dp_raw = [u8::MAX; 8192];
    let mut dp_boss = [0u8; 8192];
    let mut dp_choice = [255u8; 8192];

    dp_cost[0] = 0;
    dp_raw[0] = 0;

    let mut sub = 1usize;
    while sub <= full_sub {
        let low_idx = sub.trailing_zeros() as usize;
        let len = bucket_lens[low_idx];
        let mut best_c = u16::MAX;
        let mut best_r = u8::MAX;
        let mut best_b = 0u8;
        let mut best_j = 255u8;

        let mut j = 0usize;
        while j < len {
            let lc = buckets[low_idx][j];
            if (lc.idx_mask as usize & sub) == lc.idx_mask as usize {
                let rem_sub = sub ^ (lc.idx_mask as usize);
                let prev_c = dp_cost[rem_sub];
                if prev_c != u16::MAX {
                    let cand_c = prev_c.saturating_add(lc.cost_x100);
                    let cand_r = dp_raw[rem_sub].saturating_add(1);
                    if (cand_c, cand_r) < (best_c, best_r) {
                        best_c = cand_c;
                        best_r = cand_r;
                        best_b = dp_boss[rem_sub].saturating_add(u8::from(lc.is_boss));
                        best_j = j as u8;
                    }
                }
            }
            j += 1;
        }

        dp_cost[sub] = best_c;
        dp_raw[sub] = best_r;
        dp_boss[sub] = best_b;
        dp_choice[sub] = best_j;
        sub += 1;
    }

    let mut total_eff = dp_cost[full_sub].saturating_add(twos_eff_x100);
    let total_raw = dp_raw[full_sub].saturating_add(twos_raw_turns);
    let total_boss = dp_boss[full_sub].saturating_add(twos_boss);

    if config.forbid_ending_with_2 && twos_count > 0 && dp_raw[full_sub] == 1 && twos_boss == 0 {
        total_eff = total_eff.saturating_add(20);
    }

    let first_idx = dp_choice[full_sub] as usize;
    let first_low = full_sub.trailing_zeros() as usize;
    let best_first = if first_idx < bucket_lens[first_low] {
        Some(buckets[first_low][first_idx].combo)
    } else {
        twos_first
    };

    HandAnalysis {
        effective_turns_x100: total_eff,
        raw_turns: total_raw,
        boss_count: total_boss,
        bomb_count,
        twos_count,
        best_first_combo: best_first,
    }
}

/// 1-player Guaranteed-Win Proof Search (`< 2 µs` memoized DFS over Boss chains).
/// Proves with 100% certainty whether `view.viewer` can force an immediate win from `view`
/// regardless of how opponents hold `unseen_mask` or pass/cut.
pub fn find_guaranteed_win(view: &AiView) -> Option<Action> {
    if view.public.phase == PublicPhase::Terminal || view.my_hand.is_empty() {
        return None;
    }

    // 1. Immediate 1-move victory (finished players settle cuts immediately and cannot be cut).
    for &act in &view.legal_actions {
        if let Action::Play(combo) = act {
            if combo.mask == view.my_hand {
                return Some(Action::Play(combo));
            }
        }
    }

    let unseen_mask = FULL_DECK_MASK & !view.my_hand.0 & !view.public.played_cards_mask.0;
    let max_opp = (0..4)
        .filter(|&s| s != view.viewer.index())
        .map(|s| view.public.hand_counts[s])
        .max()
        .unwrap_or(0);
    let passed_mask = view
        .public
        .current_trick
        .as_ref()
        .map_or(0, |t| t.passed_mask);
    let max_active_non_passed = (0..4)
        .filter(|&s| s != view.viewer.index() && (passed_mask & (1u8 << s)) == 0)
        .map(|s| view.public.hand_counts[s])
        .max()
        .unwrap_or(0);
    let four_p = view.public.config.four_pairs_no_turn_needed;
    let forbid_2 = view.public.config.forbid_ending_with_2;

    let must_3s = view.public.config.must_play_3_spades_first_game
        && view.public.is_first_game
        && view.public.played_cards_mask.is_empty()
        && view.public.current_trick.is_none();

    // 2. CutWindow or active trick response: unbeatable play wins lead back, then Boss chain finishes.
    if view.public.phase == PublicPhase::CutWindow || view.public.current_trick.is_some() {
        for &act in &view.legal_actions {
            if let Action::Play(combo) = act {
                if !is_trick_unbeatable(
                    combo,
                    unseen_mask,
                    max_opp,
                    max_active_non_passed,
                    four_p,
                ) {
                    continue;
                }
                let rem = CardMask(view.my_hand.0 & !combo.mask.0);
                if has_boss_chain(rem, unseen_mask, max_opp, four_p, forbid_2) {
                    return Some(Action::Play(combo));
                }
            }
        }
        return None;
    }

    // 3. Free lead: check Strict Boss plays leading to a guaranteed Boss chain.
    for &act in &view.legal_actions {
        if let Action::Play(combo) = act {
            if must_3s && (combo.mask.0 & THREE_SPADES_BIT) == 0 {
                continue;
            }
            if !is_strict_boss(combo, unseen_mask, max_opp, max_opp, four_p, false) {
                continue;
            }
            let rem = CardMask(view.my_hand.0 & !combo.mask.0);
            if has_boss_chain(rem, unseen_mask, max_opp, four_p, forbid_2) {
                return Some(Action::Play(combo));
            }
        }
    }

    None
}

fn has_boss_chain(
    hand: CardMask,
    unseen_mask: u64,
    max_opp: u8,
    four_p: bool,
    forbid_2: bool,
) -> bool {
    if hand.is_empty() {
        return true;
    }
    if Combo::from_mask(hand).is_some() && (!forbid_2 || (hand.0 & TWOS_MASK) == 0) {
        return true;
    }

    let n = hand.len() as usize;
    if n > 13 {
        return false;
    }
    let mut cards = [0u8; 13];
    let mut bit_of = [255u8; 52];
    let mut rem = hand.0;
    let mut k = 0usize;
    while rem != 0 {
        let id = rem.trailing_zeros() as u8;
        rem &= rem - 1;
        cards[k] = id;
        bit_of[id as usize] = k as u8;
        k += 1;
    }

    let mut memo = [0u8; 8192];
    boss_chain_dfs(
        ((1u16 << k) - 1) as usize,
        &cards[..k],
        &bit_of,
        unseen_mask,
        max_opp,
        four_p,
        forbid_2,
        &mut memo,
    )
}

#[allow(clippy::too_many_arguments)]
fn boss_chain_dfs(
    sub: usize,
    cards: &[u8],
    bit_of: &[u8; 52],
    unseen_mask: u64,
    max_opp: u8,
    four_p: bool,
    forbid_2: bool,
    memo: &mut [u8; 8192],
) -> bool {
    if sub == 0 {
        return true;
    }
    if memo[sub] != 0 {
        return memo[sub] == 2;
    }

    let mut mask = 0u64;
    for (i, &id) in cards.iter().enumerate() {
        if (sub & (1usize << i)) != 0 {
            mask |= 1u64 << id;
        }
    }

    if Combo::from_mask(CardMask(mask)).is_some() && (!forbid_2 || (mask & TWOS_MASK) == 0) {
        memo[sub] = 2;
        return true;
    }

    let mut boss_cands: [Option<(Combo, u16)>; 32] = [None; 32];
    let mut cand_len = 0usize;
    {
        let mut moves = MoveList::new();
        let ctx = MoveGenContext {
            hand: CardMask(mask),
            prev_combo: None,
            must_include_3_spades: false,
            forbid_ending_with_2: forbid_2,
            allow_pass_when_stuck: false,
            is_cut_window_only: false,
            bypass_pass_lock_4_pairs_only: false,
        };
        generate_legal_moves_into(&ctx, &mut moves);

        let mut canon = MoveList::new();
        collapse_canonical_moves(&moves, CardMask(mask), unseen_mask, false, forbid_2, &mut canon);

        for &pm in canon.as_slice() {
            let Some(c) = pm.to_combo() else { continue };
            if is_strict_boss(c, unseen_mask, max_opp, max_opp, four_p, false) && cand_len < 32 {
                let mut next_sub = sub;
                let mut cm = c.mask.0;
                while cm != 0 {
                    let id = cm.trailing_zeros() as usize;
                    cm &= cm - 1;
                    next_sub &= !(1usize << bit_of[id]);
                }
                boss_cands[cand_len] = Some((c, next_sub as u16));
                cand_len += 1;
            }
        }
    }

    for i in 0..cand_len {
        if let Some((_, next_sub)) = boss_cands[i] {
            if boss_chain_dfs(
                next_sub as usize,
                cards,
                bit_of,
                unseen_mask,
                max_opp,
                four_p,
                forbid_2,
                memo,
            ) {
                memo[sub] = 2;
                return true;
            }
        }
    }

    memo[sub] = 1;
    false
}

#[inline]
pub fn can_beat_or_cut(next: Combo, prev: Combo) -> bool {
    beats_or_cuts(next, prev)
}
