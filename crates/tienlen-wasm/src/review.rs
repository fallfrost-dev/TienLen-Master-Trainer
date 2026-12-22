use super::*;
use tienlen_ai::{review::assess, BeliefModel};
use tienlen_core::Xoshiro256PlusPlus;

// The complete engine clone is sealed in table.worker; only its AiView can
// reach the evaluator. No later action can change this pre-decision belief.
pub(super) struct TurnSnapshot {
    game: GameState,
    belief: BeliefModel,
    action: Action,
    fast: Option<tienlen_ai::review::Assessment>,
}

impl TurnSnapshot {
    pub(super) fn capture(game: &GameState, action: Action) -> Self {
        let view = game.ai_view(game.current_turn());
        let params = AiConfig::master(BotArchetype::PredatorEV, 0).params;
        Self {
            game: game.clone(),
            belief: BeliefModel::from_view(&view, &params, true),
            action,
            fast: None,
        }
    }
    fn restore(&self, seed: u32) -> Result<GameState, String> {
        if seed == 0 {
            return Ok(self.game.clone());
        }
        let view = self.game.ai_view(self.game.current_turn());
        let hands = self
            .belief
            .sample_determinization(&mut Xoshiro256PlusPlus::from_seed(seed.into()));
        GameState::from_view_determinization(&view, hands).map_err(|e| format!("{e:?}"))
    }
}

// Warm the preliminary scan after posting a human move. This exports no
// recommendations until the terminal guard in analyze_game has passed.
#[no_mangle]
pub extern "C" fn scan_latest(id: u32) {
    let mut sessions = SESSIONS.lock().unwrap();
    if let Some(t) = sessions.get_mut(&id).and_then(|s| s.turns.last_mut()) {
        if t.fast.is_none() {
            let view = t.game.ai_view(t.game.current_turn());
            t.fast = Some(assess(&view, t.action, &t.belief, false));
        }
    }
}

fn analyze(turns: &[TurnSnapshot]) -> String {
    let scan = |i: usize, deep: bool| {
        let t = &turns[i];
        if !deep {
            if let Some(fast) = &t.fast {
                return fast.clone();
            }
        }
        let view = t.game.ai_view(t.game.current_turn());
        assess(&view, t.action, &t.belief, deep)
    };
    let mut reviews: Vec<_> = (0..turns.len()).map(|i| scan(i, false)).collect();
    let mut order: Vec<_> = (0..turns.len())
        .filter(|&i| reviews[i].loss >= 0.4)
        .collect();
    order.sort_by(|&i, &j| reviews[j].loss.total_cmp(&reviews[i].loss));
    for i in order.into_iter().take(3) {
        reviews[i] = scan(i, true);
    }
    let mut out = String::from("{\"turns\":[");
    for (i, (t, r)) in turns.iter().zip(reviews).enumerate() {
        let v = t.game.ai_view(t.game.current_turn());
        if i > 0 {
            out.push(',');
        }
        write!(out, r#"{{"turnIndex":{i},"view":"#).unwrap();
        encode_ai_view(&mut out, &v);
        out.push_str(",\"playerMove\":");
        encode_action(&mut out, t.action);
        out.push_str(",\"bestMove\":");
        encode_action(&mut out, r.best);
        write!(out,r#","evLoss":{},"deep":{},"severity":"{}","winProbBefore":{},"winProbAfter":{},"reasons":["#,r.loss,r.deep,r.severity(),r.wins[0],r.wins[1]).unwrap();
        for (j, code) in r.reasons.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            write!(out,r#"{{"code":"{code:?}","before":{},"after":{},"threatSeat":{},"threatCards":{},"bombProb":{}}}"#,r.before,r.after,r.next,v.public.hand_counts[r.next],r.bomb_prob).unwrap();
        }
        out.push_str("]}");
    }
    out.push_str("]}");
    out
}

fn terminal(sessions: &BTreeMap<u32, TableSession>, id: u32) -> Result<&TableSession, String> {
    sessions
        .get(&id)
        .filter(|s| s.game.is_terminal())
        .ok_or_else(|| "review requires a completed game".into())
}

fn output(result: Result<String, String>) -> *const u8 {
    write_output_str(&result.unwrap_or_else(|e| format!("{{\"error\":{}}}", quoted(&e))))
}

#[no_mangle]
pub extern "C" fn analyze_game(id: u32) -> *const u8 {
    let sessions = SESSIONS.lock().unwrap();
    output(terminal(&sessions, id).map(|s| analyze(&s.turns)))
}

fn replay(id: u32, index: u32, seed: u32) -> Result<String, String> {
    let mut sessions = SESSIONS.lock().unwrap();
    let source = terminal(&sessions, id)?;
    let turn = source.turns.get(index as usize).ok_or("turn not found")?;
    let game = turn.restore(seed)?;
    let human_seat = source.human_seat;
    let memory = MemoryEngine::new(
        source.memory.config,
        human_seat,
        game.ai_view(human_seat).my_hand,
    )
    .map_err(|e| format!("{e:?}"))?;
    let session = TableSession {
        game,
        memory,
        human_seat,
        arena: true,
        turns: vec![],
        assistance_mode: source.assistance_mode,
        user_profile: None,
        pending_probe: None,
        terminal_report: None,
    };
    let mut next = NEXT_SESSION_ID.lock().unwrap();
    let new_id = *next;
    *next = new_id.wrapping_add(1).max(1);
    let mut out = format!("{{\"sessionId\":{new_id},\"snapshot\":");
    encode_human_snapshot(&mut out, &session);
    out.push('}');
    sessions.retain(|&key, _| key == id);
    sessions.insert(new_id, session);
    Ok(out)
}

#[no_mangle]
pub extern "C" fn table_replay(id: u32, index: u32, seed: u32) -> *const u8 {
    output(replay(id, index, seed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(out: *const u8) -> Json {
        assert!(!out.is_null());
        let buf = OUTPUT_BUF.lock().unwrap();
        parse_json(std::str::from_utf8(&buf[4..]).unwrap()).unwrap()
    }

    #[test]
    fn arena_analysis_and_replay() {
        let request = r#"{"arena":true,"seed":424242,"memoryLevel":5}"#;
        let created = reply(table_create_session(request.as_ptr(), request.len()));
        let id = created.get("sessionId").unwrap().as_u64().unwrap() as u32;
        assert!(reply(analyze_game(id)).get("error").is_some());
        assert!(replay(id, 0, 0).is_err());
        let mut originals = vec![];
        loop {
            let game = SESSIONS.lock().unwrap()[&id].game.clone();
            if game.is_terminal() {
                break;
            }
            let seat = game.current_turn();
            if seat.index() == 0 {
                originals.push(game.clone());
            }
            let act = game.legal_actions(seat)[0];
            let mut req = String::from("{\"action\":");
            encode_action(&mut req, act);
            req.push('}');
            let res = reply(table_apply_action(id, req.as_ptr(), req.len()));
            assert!(res.get("error").is_none());
            assert!(res.get("triggeredProbe").is_none());
        }
        assert!(originals.len() >= 3);
        let start = std::time::Instant::now();
        let analysis = reply(analyze_game(id));
        eprintln!("review {} turns in {:?}", originals.len(), start.elapsed());
        let rows = analysis.get("turns").unwrap().as_arr().unwrap();
        assert_eq!(rows.len(), originals.len());
        let deep = rows
            .iter()
            .filter(|r| r.get("deep").unwrap().as_bool() == Some(true))
            .count();
        assert!((1..=3).contains(&deep));
        for (i, g) in originals.iter().enumerate() {
            let view = g.ai_view(PlayerId(0));
            let row = &rows[i];
            assert!(view
                .legal_actions
                .contains(&decode_action(row.get("bestMove").unwrap()).unwrap()));
            let snap = row.get("view").unwrap();
            assert_eq!(snap.get("myHand").unwrap().as_u64(), Some(view.my_hand.0));
            assert!(snap.get("fullDealHands").is_none());
            for seed in [0, 77] {
                let restored = reply(table_replay(id, i as u32, seed));
                let new_id = restored.get("sessionId").unwrap().as_u64().unwrap() as u32;
                let sessions = SESSIONS.lock().unwrap();
                assert_eq!(sessions.len(), 2);
                let branch = &sessions[&new_id].game;
                assert_eq!(branch.ai_view(PlayerId(0)), view);
                if seed == 0 {
                    assert_eq!(branch, g);
                } else if i == 0 {
                    assert_ne!(
                        branch.ai_view(PlayerId(1)).my_hand,
                        g.ai_view(PlayerId(1)).my_hand
                    );
                }
            }
        }
        assert!(replay(id, 999, 0).is_err());
        table_create_session(request.as_ptr(), request.len());
        assert_eq!(SESSIONS.lock().unwrap().len(), 1);
        assert!(replay(id, 0, 0).is_err());
    }
}
