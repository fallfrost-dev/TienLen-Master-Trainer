//! Tactical probes are derived only from public events and the human hand.
use crate::{MemoryLedger, ProbeAnswer as A, ProbePayload as Q};
use tienlen_ai::decomp::{has_consec_pairs_in_mask, has_quad_in_mask};
use tienlen_ai::{
    hash_ai_view, AiConfig, AiParams, BeliefModel, BotArchetype, MasterAi, SolverKind,
};
use tienlen_core::{
    beats_or_cuts, generate_legal_moves, legal_actions_from_view, rank_mask, Action, AiView,
    CardMask, Combo, ComboKind, GameMode, MoveGenContext, PlayerId, PublicObservation,
    Xoshiro256PlusPlus, TWOS_MASK,
};

const RANK: [&str; 13] = [
    "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K", "A", "2",
];
fn label(c: Combo) -> String {
    c.mask
        .iter()
        .map(|id| {
            format!(
                "{}{}",
                RANK[id as usize / 4],
                ["♠", "♣", "♦", "♥"][id as usize % 4]
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Default)]
struct Threats {
    ranks: u8,
    combos: u32,
}

// Enumerate only the high rank's suit subsets. For a run each lower rank
// multiplies the number of replies but never changes who beats whom.
fn threats(l: &MemoryLedger, target: Combo, forbid: bool) -> Threats {
    let mut out = Threats::default();
    let capacity = l.max_opponent_hand_count();
    let mut scan = |width: u8, copies: u8, same: bool| {
        let size = width * copies;
        if size > capacity {
            return;
        }
        let end = if width == 1 { 13 } else { 12 };
        for top in width - 1..end {
            if top == 12 && forbid && size == capacity {
                continue;
            }
            let mut base = 0;
            let mut ways = 1;
            for r in top + 1 - width..top {
                let mut m = l.unseen_mask.0 & rank_mask(r);
                let n = m.count_ones();
                ways *= if copies == 1 {
                    n
                } else {
                    n * n.saturating_sub(1) / 2
                };
                for _ in 0..copies {
                    let b = m & m.wrapping_neg();
                    base |= b;
                    m ^= b;
                }
            }
            if ways == 0 {
                continue;
            }
            let available = l.unseen_mask.0 & rank_mask(top);
            let mut subset = available;
            let mut hit = false;
            while subset != 0 {
                if subset.count_ones() == copies as u32
                    && Combo::from_mask(CardMask(base | subset))
                        .is_some_and(|c| beats_or_cuts(c, target))
                {
                    hit = true;
                    out.combos += ways;
                }
                subset = (subset - 1) & available;
            }
            if same && hit {
                out.ranks += 1;
            }
        }
    };
    match target.kind {
        ComboKind::Single => scan(1, 1, true),
        ComboKind::Pair => scan(1, 2, true),
        ComboKind::Triple => scan(1, 3, true),
        ComboKind::Straight(n) => scan(n, 1, true),
        _ => return out,
    }
    if target.mask.0 & TWOS_MASK != 0 {
        scan(1, 4, false);
        for n in 3..=6 {
            scan(n, 2, false);
        }
    }
    out
}

// Exact set cover on at most 13 cards. Reserve a legal final group before
// partitioning the rest, so a last-two prohibition cannot invalidate the plan.
fn min_turns(hand: u64, groups: &[Combo], forbid: bool) -> Option<u8> {
    fn solve(mask: u64, groups: &[Combo], memo: &mut std::collections::BTreeMap<u64, u8>) -> u8 {
        if mask == 0 {
            return 0;
        }
        if let Some(&n) = memo.get(&mask) {
            return n;
        }
        let first = mask & mask.wrapping_neg();
        let mut best = 99;
        for c in groups {
            let m = c.mask.0;
            if m & first != 0 && m & mask == m {
                best = best.min(1 + solve(mask ^ m, groups, memo));
            }
        }
        memo.insert(mask, best);
        best
    }
    let mut memo = Default::default();
    let best = if forbid && hand & TWOS_MASK != 0 {
        groups
            .iter()
            .filter(|c| c.mask.0 & TWOS_MASK == 0)
            .map(|c| 1 + solve(hand ^ c.mask.0, groups, &mut memo))
            .min()?
    } else {
        solve(hand, groups, &mut memo)
    };
    (best <= 13).then_some(best)
}

struct Bank(Vec<(Q, u8, f32)>);
impl Bank {
    fn push(
        &mut self,
        code: u8,
        prompt: String,
        options: &[&str],
        answer: u8,
        confidence: u8,
        gain: f32,
    ) {
        self.0.push((
            Q::Tactical {
                code,
                prompt,
                options: options.iter().map(|s| s.to_string()).collect(),
                accepted: vec![],
                confidence,
            },
            answer,
            gain,
        ));
    }

    fn draw(self, level: u8, mut add: impl FnMut(Q, A, f32)) {
        let mut sums = [0.; 11];
        let group = |q: &Q, a: u8| match q {
            Q::Tactical { code: 5, .. } if a == 0 => 10,
            Q::Tactical { code, .. } => *code as usize,
            _ => unreachable!(),
        };
        for (q, a, w) in &self.0 {
            sums[group(q, *a)] += w;
        }
        let mut weights = [0., 1., 1., 1., 1., 0.8, 1.6, 1.6, 2., 14., 1.];
        if level >= 3 {
            weights[1] = 0.035;
            weights[2] = 0.035;
        }
        for (q, a, w) in self.0 {
            let g = group(&q, a);
            add(q, A::Count(a), w * weights[g] / sums[g]);
        }
    }
}

pub(crate) fn questions(
    l: &MemoryLedger,
    public: &PublicObservation,
    level: u8,
    add: impl FnMut(Q, A, f32),
) {
    let mut bank = Bank(Vec::new());
    let forbid = public.config.forbid_ending_with_2;
    for r in 9..=12 {
        bank.push(
            1,
            format!("Các đối thủ còn tổng cộng bao nhiêu lá {}?", RANK[r]),
            &[],
            l.unseen_rank_count(r as u8),
            100,
            if r == 12 { 1. } else { 0.6 },
        );
    }
    if level >= 2 {
        for id in l.my_hand.iter() {
            let n = (l.unseen_mask.0 >> (id + 1)).count_ones() as u8;
            let c = Combo::from_mask(CardMask(1 << id)).unwrap();
            bank.push(
                2,
                format!(
                    "Ngoài tay bạn còn bao nhiêu lá lẻ lớn hơn {} (tính cả chất)?",
                    label(c)
                ),
                &[],
                n,
                100,
                if n < 10 { 1. } else { 0.4 },
            );
        }
        let mut dead = Vec::new();
        let mut live = Vec::new();
        for r in 0..13 {
            let count = (l.played_mask.0 & rank_mask(r)).count_ones();
            if count == 4 {
                dead.push(r);
            } else {
                live.push((count, r));
            }
        }
        live.sort_unstable_by(|a, b| b.cmp(a));
        if live.len() >= 2 {
            for r in dead {
                let mut picks = [r, live[0].1, live[1].1];
                picks.sort_unstable();
                let opts = picks.map(|i| RANK[i as usize]);
                bank.push(
                    3,
                    "Giá trị nào đã được đánh ra đủ 4 lá?".into(),
                    &opts,
                    picks.iter().position(|&i| i == r).unwrap() as u8,
                    100,
                    1.,
                );
            }
        }
    }
    if level >= 3 && !l.my_hand.is_empty() {
        let groups: Vec<_> = generate_legal_moves(&MoveGenContext {
            hand: l.my_hand,
            prev_combo: None,
            must_include_3_spades: false,
            forbid_ending_with_2: forbid,
            allow_pass_when_stuck: false,
            is_cut_window_only: false,
            bypass_pass_lock_4_pairs_only: false,
        })
        .into_iter()
        .filter_map(|a| {
            if let Action::Play(c) = a {
                Some(c)
            } else {
                None
            }
        })
        .collect();
        for &c in &groups {
            if !matches!(
                c.kind,
                ComboKind::Single | ComboKind::Pair | ComboKind::Triple | ComboKind::Straight(_)
            ) {
                continue;
            }
            let t = threats(l, c, forbid);
            if c.kind != ComboKind::Single {
                bank.push(4,format!("Nếu mở {}, có bao nhiêu giá trị lá đỉnh khác nhau có thể đè bằng bộ cùng loại, cùng độ dài (tính chất, không chặt)?",label(c)),&[],t.ranks,100,1.);
            }
            if t.combos <= 2 {
                bank.push(5,format!("Nếu mở {}, đối thủ có thể chặn hoặc chặt không? Xét mọi cách chia bài chưa thấy.",label(c)),&["Không","Có"],u8::from(t.combos>0),100,1.);
            }
        }
        if level == 5 && l.my_hand.len() >= 3 {
            if let Some(n) = min_turns(l.my_hand.0, &groups, forbid) {
                bank.push(
                    8,
                    format!(
                        "Giữ quyền mở liên tục, bạn cần ít nhất mấy lượt để hết {} lá hiện tại{}?",
                        l.my_hand.len(),
                        if forbid { " (cấm về heo)" } else { "" }
                    ),
                    &[],
                    n,
                    100,
                    1.,
                );
            }
        }
    }
    if level >= 4 && !l.my_hand.is_empty() {
        let view = AiView {
            viewer: l.human_seat,
            my_hand: l.my_hand,
            legal_actions: legal_actions_from_view(l.human_seat, l.my_hand, public),
            public: public.clone(),
        };
        if l.pass_records.iter().any(|p| p.player != l.human_seat) {
            belief_questions(l, &view, &mut bank);
        }
        if level == 5 && public.current_turn == l.human_seat && view.legal_actions.len() >= 2 {
            decision(&view, &mut bank);
        }
    }
    bank.draw(level, add);
}

fn risk(p: u8) -> Option<u8> {
    match p {
        0..=9 => None,
        10..=14 => Some(0),
        15..=45 => Some(1),
        _ => Some(2),
    }
}

fn belief_questions(l: &MemoryLedger, view: &AiView, bank: &mut Bank) {
    // Exactly 100 draws, so each hit represents one percentage point.
    let params = AiParams::for_style(BotArchetype::PredatorEV);
    let model = BeliefModel::from_view(view, &params, true);
    let seed = hash_ai_view(view);
    let mut rng = Xoshiro256PlusPlus::from_seed(seed);
    let mut risk_counts = [0u8; 3];
    let mut draws = Vec::with_capacity(100);
    for _ in 0..100 {
        let hands = model.sample_determinization(&mut rng);
        let mut flags = [false; 3];
        for player in PlayerId::ALL {
            if player == view.viewer {
                continue;
            }
            let m = hands[player.index()].0;
            flags[0] |= has_quad_in_mask(m);
            flags[1] |= has_consec_pairs_in_mask(m, 3);
            flags[2] |= has_consec_pairs_in_mask(m, 4);
        }
        for (count, hit) in risk_counts.iter_mut().zip(flags) {
            *count += u8::from(hit);
        }
        draws.push(hands);
    }
    for (name, p) in ["tứ quý", "ba đôi thông", "bốn đôi thông"]
        .into_iter()
        .zip(risk_counts)
    {
        if let Some(tier) = risk(p) {
            bank.push(7,format!("Theo mô hình đọc lượt bỏ, nguy cơ có ít nhất một đối thủ giữ {name} ở mức nào?"),&["An toàn (<15%)","Cảnh giác (15–45%)","Cao (>45%)"],tier,p,1.);
        }
    }
    let Some(pass) = l.pass_records.last() else {
        return;
    };
    let seat = pass.player.index();
    if pass.player == view.viewer
        || l.hand_counts[seat] < 6
        || l.current_event_seq().saturating_sub(pass.event_seq) > 1
        || !matches!(
            pass.facing_combo.kind,
            ComboKind::Single | ComboKind::Pair | ComboKind::Straight(_)
        )
    {
        return;
    }
    // Reconstruct the same public history without this one signal. Ignore
    // small posterior changes where simulation noise could reverse the answer.
    let mut previous = view.clone();
    previous
        .public
        .event_history
        .remove(pass.event_seq as usize - 1);
    let reference = BeliefModel::from_view(&previous, &params, true);
    let mut rng = Xoshiro256PlusPlus::from_seed(seed);
    let mut delta = [0i16; 2];
    let mut probs = [0u8; 2];
    let indicators = |m: u64| {
        [
            m & ((0xffu64) << 44) == 0,
            has_quad_in_mask(m) || has_consec_pairs_in_mask(m, 3),
        ]
    };
    for hands in draws {
        let old = indicators(reference.sample_determinization(&mut rng)[seat].0);
        let new = indicators(hands[seat].0);
        for i in 0..2 {
            probs[i] += u8::from(new[i]);
            delta[i] += i16::from(new[i]) - i16::from(old[i]);
        }
    }
    for (i, event) in [
        "không giữ A lẫn heo",
        "giữ tứ quý hoặc ít nhất ba đôi thông",
    ]
    .into_iter()
    .enumerate()
    {
        if (3..16).contains(&delta[i].abs()) || (i == 1 && probs[i] < 10) {
            continue;
        }
        let name = ["Bạn", "Đan", "Chương", "An"][seat];
        bank.push(6,format!("{name} vừa bỏ trước {} khi còn {} lá. Theo mô hình, xác suất {name} {event} thay đổi thế nào so với khi bỏ qua tín hiệu này?",label(pass.facing_combo),l.hand_counts[seat]),&["Giảm","Tăng","Gần như không đổi"],if delta[i].abs() <= 2 { 2 } else { u8::from(delta[i]>0) },probs[i].max(100-probs[i]),if delta[i].abs() <= 2 {0.1} else {1.});
    }
}

fn decision(view: &AiView, bank: &mut Bank) {
    let next = (1..4)
        .map(|d| (view.viewer.index() + d) % 4)
        .find(|&s| view.public.hand_counts[s] > 0);
    let Some(next) = next else {
        return;
    };
    let n = view.public.hand_counts[next];
    let context = if n <= 2 {
        format!("Người kế còn {n} lá")
    } else if view.my_hand.len() == 13 {
        "Bạn chưa ra lá nào".to_string()
    } else if view.public.current_trick.is_none() {
        "Bạn được mở vòng".to_string()
    } else {
        "Bạn đang cân nhắc chặn hay bỏ lượt".to_string()
    };
    // Predator's objective is pure score EV. Convert ISMCTS normalized
    // utilities back into game points before the 0.35 comparison.
    let mut cfg = AiConfig::fast(BotArchetype::PredatorEV, 0xA1_2026);
    cfg.use_endgame_solver = false;
    let (chosen, stats) = MasterAi::new(cfg).choose_action_with_stats(view);
    if stats.solver_used != SolverKind::Ismcts {
        return;
    }
    let scale = if view.public.config.game_mode == GameMode::DemLa {
        60.
    } else {
        24.
    };
    let mut moves = stats.root_top_moves;
    moves.retain(|m| m.visits >= 3);
    if !moves.iter().max_by(|a,b| a.mean_value.total_cmp(&b.mean_value))
        .is_some_and(|best| best.action == chosen) { return; }
    moves.truncate(5);
    if moves.len() < 2 {
        return;
    }
    moves.sort_by_key(|m| match m.action {
        Action::Play(c) => c.mask.0,
        _ => 0,
    });
    let best = moves
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.mean_value.total_cmp(&b.mean_value))
        .unwrap()
        .0;
    let mut accepted = vec![];
    let mut options = vec![];
    for (i, m) in moves.iter().enumerate() {
        options.push(match m.action {
            Action::Play(c) => label(c),
            _ => "Bỏ lượt".into(),
        });
        if i != best && (moves[best].mean_value - m.mean_value) * scale < 0.35 {
            accepted.push(i as u8);
        }
    }
    if accepted.len() + 1 == moves.len() {
        return;
    }
    let prompt =
        format!("{context}. Trong các lựa chọn này, nước nào có điểm kỳ vọng cao nhất theo máy?");
    bank.0.push((
        Q::Tactical {
            code: 9,
            prompt,
            options,
            accepted,
            confidence: 0,
        },
        best as u8,
        1.,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn combo(ids: &[u8]) -> Combo {
        Combo::from_mask(CardMask(ids.iter().fold(0, |m, id| m | 1u64 << id))).unwrap()
    }
    #[test]
    fn rank_and_suit_counts_are_distinct() {
        let mut l = MemoryLedger::new(PlayerId(0), CardMask::EMPTY);
        l.hand_counts = [2, 2, 1, 1];
        l.unseen_mask = CardMask(0xf << 44);
        let t = threats(&l, combo(&[40, 41]), true);
        assert_eq!((t.ranks, t.combos), (1, 6));
        l.unseen_mask = CardMask(0xc << 44);
        assert_eq!(threats(&l, combo(&[44, 45]), true).combos, 1);
        l.unseen_mask = CardMask(0x3 << 44);
        assert_eq!(threats(&l, combo(&[46, 47]), true).combos, 0);
    }
    #[test]
    fn cuts_and_hand_capacity() {
        let mut l = MemoryLedger::new(PlayerId(0), CardMask::EMPTY);
        l.hand_counts = [2, 3, 1, 1];
        l.unseen_mask = CardMask(15);
        assert_eq!(threats(&l, combo(&[51]), false).combos, 0);
        l.hand_counts[1] = 4;
        assert_eq!(threats(&l, combo(&[51]), false).combos, 1);
    }
    #[test]
    fn windows_and_exact_partition() {
        assert_eq!(
            [9, 10, 14, 15, 45, 46].map(risk),
            [None, Some(0), Some(0), Some(1), Some(1), Some(2)]
        );
        let cards = [
            combo(&[4]),
            combo(&[8]),
            combo(&[12]),
            combo(&[4, 8, 12]),
            combo(&[51]),
        ];
        assert_eq!(
            min_turns(cards[3].mask.0 | cards[4].mask.0, &cards, true),
            Some(2)
        );
        assert_eq!(min_turns(cards[4].mask.0, &cards[4..], true), None);
    }
}
