pub mod json;
#[cfg(target_arch="wasm32")]
fn expired()->bool {
    #[link(wasm_import_module="env")]
    extern "C" {fn budget_expired()->i32;}
    // Imported from the worker clock, without shared memory or wall-clock timestamps.
    unsafe {budget_expired()!=0}
}

mod review;
pub use review::{analyze_game, table_replay};

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Mutex;

use tienlen_ai::{AiConfig, AiSearchStats, BotArchetype, MasterAi, SolverKind};
use tienlen_core::{
    legal_actions_from_view, Action, AiView, CardMask, Combo, ComboKind, GameMode, GameState,
    PenaltyTable, PlayerId, PublicEvent, PublicObservation, PublicPhase, PublicTrickState,
    RuleConfig, ToiTrangKind, FULL_DECK_MASK,
};
use tienlen_memory::{
    classify_probe_error, find_drill_deal, score_probe, AssistanceMode, CombatHudContract,
    DrillArchetype, ForensicGrade, LagBucket, LiveMemoryInput, MatchForensicReport, MemoryConfig,
    MemoryEngine, MemoryErrorKind, MemoryLevel, OpponentCardDisplay, PhantomDetail, PhaseBucket,
    ProbeAnswer, ProbeCadence, ProbeFeedbackTiming, ProbeInstance, ProbeKind, ProbePayload,
    QueryPolarity, SuitConfusionDetail, TimerPolicy, TrickStep, TriggerWindow, UserMemoryProfile,
};

use crate::json::{parse_json, push_json_str, Json};

static OUTPUT_BUF: Mutex<Vec<u8>> = Mutex::new(Vec::new());
static SESSIONS: Mutex<BTreeMap<u32, TableSession>> = Mutex::new(BTreeMap::new());
static NEXT_SESSION_ID: Mutex<u32> = Mutex::new(1);

struct TableSession {
    turns: Vec<review::TurnSnapshot>,
    arena: bool,
    game: GameState,
    memory: MemoryEngine,
    human_seat: PlayerId,
    assistance_mode: AssistanceMode,
    user_profile: Option<UserMemoryProfile>,
    pending_probe: Option<ProbeInstance>,
    terminal_report: Option<MatchForensicReport>,
}

/// Allocates `size` zero-initialized bytes in WASM linear memory for JS input writing.
#[no_mangle]
pub extern "C" fn alloc(size: usize) -> *mut u8 {
    let mut buf = vec![0u8; size.max(1)];
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

/// Frees an input buffer previously allocated by [`alloc`].
#[no_mangle]
pub extern "C" fn dealloc(ptr: *mut u8, size: usize) {
    if !ptr.is_null() {
        let cap = size.max(1);
        unsafe {
            let _ = Vec::from_raw_parts(ptr, cap, cap);
        }
    }
}

fn read_input_str(ptr: *const u8, len: usize) -> Result<String, String> {
    if ptr.is_null() || len == 0 {
        return Err("empty input buffer".into());
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(slice)
        .map(|s| s.to_string())
        .map_err(|_| "invalid utf-8 input".to_string())
}

fn write_output_str(s: &str) -> *const u8 {
    let mut buf = OUTPUT_BUF.lock().unwrap();
    buf.clear();
    let bytes = s.as_bytes();
    let len_le = (bytes.len() as u32).to_le_bytes();
    buf.extend_from_slice(&len_le);
    buf.extend_from_slice(bytes);
    buf.as_ptr()
}

fn style_from_code(code: u32) -> BotArchetype {
    match code {
        0 => BotArchetype::TempoAssassin,
        1 => BotArchetype::ControlTrap,
        _ => BotArchetype::PredatorEV,
    }
}

/// C-ABI entry point for `ai.worker.ts`:
/// Accepts strictly sanitized `AiView` JSON + `budget_ms` + `style_code` (`0=Tempo, 1=Control, 2=Predator`).
/// Returns `{ "action": ..., "searchStats": ... }`.
#[no_mangle]
pub extern "C" fn ai_choose_action_json(
    ptr: *const u8,
    len: usize,
    budget_ms: u32,
    style_code: u32,
) -> *const u8 {
    let res = (|| -> Result<String, String> {
        let raw = read_input_str(ptr, len)?;
        let json = parse_json(&raw)?;
        let view = decode_ai_view(&json)?;
        let style = style_from_code(style_code);

        let mut cfg = if budget_ms <= 200 {
            AiConfig::fast(style, 0xA1_2026)
        } else if budget_ms >= 800 {
            AiConfig::deep(style, 0xA1_2026)
        } else {
            AiConfig::master(style, 0xA1_2026)
        };
        // Adaptive scaling for smooth browser experience
        if budget_ms <= 200 {
            cfg.iterations = 350;
            cfg.endgame_determinizations = 12;
        } else if budget_ms >= 800 {
            cfg.iterations = 1800;
            cfg.endgame_determinizations = 32;
        } else {
            cfg.iterations = 900;
            cfg.endgame_determinizations = 24;
        }

        let mut ai = MasterAi::new(cfg);
        #[cfg(target_arch="wasm32")]
        if json.get("mobile").and_then(Json::as_bool)==Some(true){ai.set_stop_check(expired);}
        if let Some(p)=json.get("behavior"){
            let rate=|name:&str|p.get(name).and_then(Json::as_f32).unwrap_or(0.5).clamp(0.,1.);
            ai.profile=tienlen_ai::behavior::PlayerBehaviorProfile{
                games_played:p.get("games_played").and_then(Json::as_u64).unwrap_or(0) as u32,
                pig_hold_tendency:rate("pig_hold_tendency"),
                bomb_trap_tendency:rate("bomb_trap_tendency"),
                combo_break_rate:rate("combo_break_rate"),
                early_tempo_aggression:rate("early_tempo_aggression"),
                endgame_pair_bias:rate("endgame_pair_bias"),
                bluff_pass_rate:rate("bluff_pass_rate"),
            };
        }
        let (action, stats) = ai.choose_action_with_stats(&view);

        let mut out = String::with_capacity(512);
        out.push_str("{\"action\":");
        encode_action(&mut out, action);
        out.push_str(",\"searchStats\":");
        encode_search_stats(&mut out, &stats);
        out.push('}');
        Ok(out)
    })();

    match res {
        Ok(s) => write_output_str(&s),
        Err(e) => write_output_str(&format!("{{\"error\":{}}}", quoted(&e))),
    }
}

/// C-ABI entry point for `table.worker.ts`: creates a new session from `START_ROUND` JSON.
#[no_mangle]
pub extern "C" fn table_create_session(ptr: *const u8, len: usize) -> *const u8 {
    let res = (|| -> Result<String, String> {
        let raw = read_input_str(ptr, len)?;
        let json = parse_json(&raw)?;

        let seed = json.get("seed").and_then(Json::as_u64).unwrap_or(1);
        let rule_cfg = json
            .get("ruleConfig")
            .map(decode_rule_config)
            .transpose()?
            .unwrap_or_default();
        let level_num = json.get("memoryLevel").and_then(Json::as_u64).unwrap_or(2) as u8;
        let level = MemoryLevel::from_u8(level_num).unwrap_or(MemoryLevel::L2HighTier);
        let assistance = match json.get("assistanceMode").and_then(Json::as_str) {
            Some("CombatProBlind") => AssistanceMode::CombatProBlind,
            Some("DrillFocused") => AssistanceMode::DrillFocused,
            _ => AssistanceMode::CombatStandard,
        };
        let cadence = match json.get("cadence").and_then(Json::as_str) {
            Some("Light") => ProbeCadence::Light,
            Some("Intensive") => ProbeCadence::Intensive,
            _ => ProbeCadence::Standard,
        };
        let timer_policy = match json
            .get("timerPolicy")
            .and_then(|t| t.get("type"))
            .and_then(Json::as_str)
        {
            Some("UntimedPractice") => TimerPolicy::UntimedPractice,
            _ => {
                let auto = json
                    .get("timerPolicy")
                    .and_then(|t| t.get("autoSubmitOnExpire"))
                    .and_then(Json::as_bool)
                    .unwrap_or(true);
                TimerPolicy::StrictTimed {
                    auto_submit_on_expire: auto,
                }
            }
        };
        let human_seat = PlayerId::new(
            json.get("humanSeat")
                .and_then(Json::as_u64)
                .unwrap_or(0) as u8,
        );
        let is_first_game = json
            .get("isFirstGame")
            .and_then(Json::as_bool)
            .unwrap_or(true);

        let drill_opt = json
            .get("drillArchetype")
            .and_then(Json::as_str)
            .and_then(decode_drill_archetype);

        let profile = json
            .get("userProfile")
            .map(decode_user_profile)
            .unwrap_or_default();
        let mut mem_cfg = match assistance {
            AssistanceMode::CombatStandard => MemoryConfig::combat_default(level, seed ^ 0xBEEF),
            AssistanceMode::CombatProBlind => MemoryConfig::combat_pro_blind(level, seed ^ 0xBEEF),
            AssistanceMode::DrillFocused => MemoryConfig::drill_default(level, seed ^ 0xBEEF),
        };
        mem_cfg.exact_recall = json.get("exactRecall").and_then(Json::as_bool) == Some(true);
        mem_cfg.cadence = cadence;
        mem_cfg.timer_policy = timer_policy;

        let game = if let Some(arch) = drill_opt {
            let deal = find_drill_deal(seed, arch, human_seat, &profile, &rule_cfg, is_first_game);
            GameState::from_hands(deal.hands, deal.deal_seed, rule_cfg, is_first_game, None)
                .map_err(|e| format!("{e:?}"))?
        } else {
            GameState::new(seed, rule_cfg, is_first_game, None)
        };

        let init_hand = game.ai_view(human_seat).my_hand;
        let mut memory = MemoryEngine::new(mem_cfg, human_seat, init_hand)
            .map_err(|e| format!("{e:?}"))?;

        memory.scheduler.tactical_errors = std::array::from_fn(|i| {
            json.get("tacticalErrors").and_then(Json::as_arr).and_then(|a| a.get(i))
                .and_then(Json::as_u64).unwrap_or(0).min(u32::MAX as u64) as u32
        });
        if let Some(history) = json.get("tacticalBalance").and_then(Json::as_arr) {
            for answer in history.iter().filter_map(Json::as_bool) {
                memory.scheduler.information_gain.record(answer);
            }
        }
        let mut next_id_guard = NEXT_SESSION_ID.lock().unwrap();
        let session_id = *next_id_guard;
        *next_id_guard = session_id.wrapping_add(1).max(1);
        drop(next_id_guard);

        let mut session = TableSession {
            turns: Vec::new(),
            arena: json.get("arena").and_then(Json::as_bool).unwrap_or(false),
            game,
            memory,
            human_seat,
            assistance_mode: assistance,
            user_profile: Some(profile),
            pending_probe: None,
            terminal_report: None,
        };

        // If dealt instant-win Tới Trắng, finalize forensic report immediately
        if session.game.is_terminal() {
            let report = session
                .memory
                .finalize_round(
                    session.game.public(),
                    session.game.reveal_hands_if_terminal(),
                )
                .map_err(|e| format!("{e:?}"))?;
            session.terminal_report = Some(report);
        }

        let mut out = String::with_capacity(2048);
        let _ = write!(out, "{{\"sessionId\":{session_id},\"snapshot\":");
        encode_human_snapshot(&mut out, &session);
        out.push('}');

        // A worker owns one round plus its latest branch.
        let mut sessions = SESSIONS.lock().unwrap();
        sessions.clear();
        sessions.insert(session_id, session);
        Ok(out)
    })();

    match res {
        Ok(s) => write_output_str(&s),
        Err(e) => write_output_str(&format!("{{\"error\":{}}}", quoted(&e))),
    }
}

/// Projects strictly sanitized `AiView` for `seat` in `session_id`.
#[no_mangle]
pub extern "C" fn table_project_ai_view(session_id: u32, seat: u32) -> *const u8 {
    let sessions = SESSIONS.lock().unwrap();
    let Some(session) = sessions.get(&session_id) else {
        return write_output_str("{\"error\":\"session not found\"}");
    };
    let view = session.game.ai_view(PlayerId::new(seat as u8));
    let mut out = String::with_capacity(1024);
    encode_ai_view(&mut out, &view);
    write_output_str(&out)
}

/// Applies human or bot action to `session_id`, evaluates stochastic memory probes,
/// and emits terminal forensic report if the round ends.
#[no_mangle]
pub extern "C" fn table_apply_action(session_id: u32, ptr: *const u8, len: usize) -> *const u8 {
    let res = (|| -> Result<String, String> {
        let raw = read_input_str(ptr, len)?;
        let json = parse_json(&raw)?;
        let action_json = json
            .get("action")
            .ok_or_else(|| "missing action".to_string())?;
        let action = decode_action(action_json)?;
        let now_ms = json.get("nowMs").and_then(Json::as_u64).unwrap_or(0);

        let mut sessions = SESSIONS.lock().unwrap();
        let session = sessions
            .get_mut(&session_id)
            .ok_or_else(|| "session not found".to_string())?;

        if let Some(seat_num) = json.get("seat").and_then(Json::as_u64) {
            let expected_seat = PlayerId::new(seat_num as u8);
            if session.game.current_turn() != expected_seat {
                return Err(format!(
                    "seat mismatch: expected {}, got {}",
                    session.game.current_turn(),
                    expected_seat
                ));
            }
        }

        let snapshot = (session.game.current_turn() == session.human_seat)
            .then(|| review::TurnSnapshot::capture(&session.game, action));
        session
            .game
            .step(action)
            .map_err(|e| format!("illegal move: {e:?}"))?;

        if let Some(turn) = snapshot {
            session.turns.push(turn);
        }
        let hv = session.game.ai_view(session.human_seat);
        let input = LiveMemoryInput {
                human_seat: session.human_seat,
                my_hand: hv.my_hand,
                public: &hv.public,
                now_ms,
            };
        let probe_dec = if session.arena {
            session.memory.ledger.sync(&input);
            tienlen_memory::ProbeDecision::None
        } else {
            session.memory.step(&input, session.user_profile.as_ref())
        };

        let mut triggered_probe: Option<ProbeInstance> = None;
        if let tienlen_memory::ProbeDecision::Trigger(p) = probe_dec {
            session.pending_probe = Some(p.clone());
            triggered_probe = Some(p);
        }

        if session.game.is_terminal() && session.terminal_report.is_none() {
            let report = session
                .memory
                .finalize_round(
                    session.game.public(),
                    session.game.reveal_hands_if_terminal(),
                )
                .map_err(|e| format!("{e:?}"))?;
            session.terminal_report = Some(report);
        }

        let mut out = String::with_capacity(2048);
        out.push_str("{\"snapshot\":");
        encode_human_snapshot(&mut out, session);
        if let Some(ref p) = triggered_probe {
            out.push_str(",\"triggeredProbe\":");
            encode_probe_instance(&mut out, p, session.assistance_mode);
        }
        if session.game.is_terminal() {
            if let (Some(scores), Some(rep), Some(hands)) = (
                session.game.round_scores(),
                session.terminal_report.as_ref(),
                session.game.reveal_hands_if_terminal(),
            ) {
                out.push_str(",\"terminal\":{\"roundScores\":");
                encode_i32_4(&mut out, scores);
                out.push_str(",\"forensicReport\":");
                encode_forensic_report(&mut out, rep, session.game.public());
                out.push_str(",\"fullDealHands\":");
                encode_mask_4(&mut out, hands);
                out.push('}');
            }
        }
        out.push('}');
        Ok(out)
    })();

    match res {
        Ok(s) => write_output_str(&s),
        Err(e) => write_output_str(&format!("{{\"error\":{}}}", quoted(&e))),
    }
}

/// Submits the user's answer to an active probe.
#[no_mangle]
pub extern "C" fn table_submit_probe(session_id: u32, ptr: *const u8, len: usize) -> *const u8 {
    let res = (|| -> Result<String, String> {
        let raw = read_input_str(ptr, len)?;
        let json = parse_json(&raw)?;
        let probe_id = json.get("probeId").and_then(Json::as_u64).unwrap_or(0) as u32;
        let latency_ms = json.get("latencyMs").and_then(Json::as_u64).unwrap_or(0);
        let timed_out = json
            .get("timedOut")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        let ans = match json.get("answer") {
            Some(Json::Null) | None => None,
            Some(v) => Some(decode_probe_answer(v)?),
        };

        let mut sessions = SESSIONS.lock().unwrap();
        let session = sessions
            .get_mut(&session_id)
            .ok_or_else(|| "session not found".to_string())?;
        let probe = session
            .pending_probe
            .take()
            .filter(|p| p.probe_id == probe_id)
            .ok_or_else(|| "matching pending probe not found".to_string())?;

        session
            .memory
            .submit_probe(probe.clone(), ans.clone(), latency_ms, timed_out);

        let mut out = String::with_capacity(512);
        let _ = write!(
            out,
            "{{\"type\":\"PROBE_RECORDED\",\"probeId\":{},\"latencyMs\":{}",
            probe_id, latency_ms
        );
        if session.assistance_mode == AssistanceMode::DrillFocused {
            let (acc, _) = score_probe(&probe, ans.as_ref(), latency_ms, timed_out);
            let cls = classify_probe_error(&probe, ans.as_ref(), timed_out, acc);
            let is_correct = (acc - 1.0).abs() < 1e-6 || (matches!(probe.payload, ProbePayload::Tactical { code: 9, .. }) && acc >= 0.8);
            out.push_str(",\"immediateFeedback\":{\"isCorrect\":");
            out.push_str(if is_correct { "true" } else { "false" });
            out.push_str(",\"expected\":");
            encode_probe_answer(&mut out, &probe.expected);
            out.push_str(",\"primaryError\":");
            match cls.primary_error {
                Some(e) => out.push_str(&quoted(error_kind_name(e))),
                None => out.push_str("null"),
            }
            out.push('}');
        }
        out.push('}');
        Ok(out)
    })();

    match res {
        Ok(s) => write_output_str(&s),
        Err(e) => write_output_str(&format!("{{\"error\":{}}}", quoted(&e))),
    }
}

/// Returns the post-match forensic report once the round is Terminal.
#[no_mangle]
pub extern "C" fn table_get_forensic_report(session_id: u32) -> *const u8 {
    let sessions = SESSIONS.lock().unwrap();
    let Some(session) = sessions.get(&session_id) else {
        return write_output_str("{\"error\":\"session not found\"}");
    };
    if !session.game.is_terminal() {
        return write_output_str("{\"error\":\"round is not terminal yet\"}");
    }
    if let (Some(scores), Some(rep), Some(hands)) = (
        session.game.round_scores(),
        session.terminal_report.as_ref(),
        session.game.reveal_hands_if_terminal(),
    ) {
        let mut out = String::with_capacity(4096);
        out.push_str("{\"roundScores\":");
        encode_i32_4(&mut out, scores);
        out.push_str(",\"forensicReport\":");
        encode_forensic_report(&mut out, rep, session.game.public());
        out.push_str(",\"fullDealHands\":");
        encode_mask_4(&mut out, hands);
        out.push('}');
        write_output_str(&out)
    } else {
        write_output_str("{\"error\":\"forensic report unavailable\"}")
    }
}

// ============================================================================
// JSON Decoding Helpers
// ============================================================================

fn decode_rule_config(j: &Json) -> Result<RuleConfig, String> {
    let mut cfg = RuleConfig::default();
    if let Some(m) = j.get("gameMode").and_then(Json::as_str) {
        cfg.game_mode = match m {
            "NhatNhiBaBet" => GameMode::NhatNhiBaBet,
            _ => GameMode::DemLa,
        };
    }
    if let Some(b) = j.get("mustPlay3SpadesFirstGame").and_then(Json::as_bool) {
        cfg.must_play_3_spades_first_game = b;
    }
    if let Some(b) = j.get("forbidEndingWith2").and_then(Json::as_bool) {
        cfg.forbid_ending_with_2 = b;
    }
    if let Some(b) = j.get("fourPairsNoTurnNeeded").and_then(Json::as_bool) {
        cfg.four_pairs_no_turn_needed = b;
    }
    if let Some(b) = j.get("enableToiTrang").and_then(Json::as_bool) {
        cfg.enable_toi_trang = b;
    }
    if let Some(b) = j.get("toiTrangQuad3FirstGame").and_then(Json::as_bool) {
        cfg.toi_trang_quad_3_first_game = b;
    }
    if let Some(b) = j.get("toiTrangSameColor").and_then(Json::as_bool) {
        cfg.toi_trang_same_color = b;
    }
    if let Some(p) = j.get("penalties") {
        let mut pt = PenaltyTable::default();
        if let Some(v) = p.get("black2").and_then(Json::as_i32) {
            pt.black_2 = v;
        }
        if let Some(v) = p.get("red2").and_then(Json::as_i32) {
            pt.red_2 = v;
        }
        if let Some(v) = p.get("threePairs").and_then(Json::as_i32) {
            pt.three_pairs = v;
        }
        if let Some(v) = p.get("quad").and_then(Json::as_i32) {
            pt.quad = v;
        }
        if let Some(v) = p.get("fourPairs").and_then(Json::as_i32) {
            pt.four_pairs = v;
        }
        if let Some(v) = p.get("fivePairs").and_then(Json::as_i32) {
            pt.five_pairs = v;
        }
        if let Some(v) = p.get("sixPairs").and_then(Json::as_i32) {
            pt.six_pairs = v;
        }
        cfg.penalties = pt;
    }
    Ok(cfg)
}

fn decode_combo(j: &Json) -> Result<Combo, String> {
    let mask_val = j.get("mask").and_then(Json::as_u64).ok_or("missing combo mask")?;
    let mask = CardMask(mask_val & FULL_DECK_MASK);
    Combo::from_mask(mask).ok_or_else(|| "invalid combo mask".to_string())
}

fn decode_action(j: &Json) -> Result<Action, String> {
    match j.get("type").and_then(Json::as_str) {
        Some("Play") => {
            let c = j
                .get("combo")
                .ok_or_else(|| "missing combo".to_string())
                .and_then(decode_combo)?;
            Ok(Action::Play(c))
        }
        Some("Pass") => Ok(Action::Pass),
        Some("DeclineCutWindow") => Ok(Action::DeclineCutWindow),
        _ => Err("invalid Action type".into()),
    }
}

fn decode_ai_view(j: &Json) -> Result<AiView, String> {
    let viewer = PlayerId::new(j.get("viewer").and_then(Json::as_u64).unwrap_or(0) as u8);
    let my_hand = CardMask(
        j.get("myHand")
            .and_then(Json::as_u64)
            .ok_or("missing myHand")?
            & FULL_DECK_MASK,
    );
    let pj = j.get("public").ok_or("missing public")?;
    let config = pj
        .get("config")
        .map(decode_rule_config)
        .transpose()?
        .unwrap_or_default();
    let is_first_game = pj
        .get("isFirstGame")
        .and_then(Json::as_bool)
        .unwrap_or(true);
    let starting_player = PlayerId::new(
        pj.get("startingPlayer")
            .and_then(Json::as_u64)
            .unwrap_or(0) as u8,
    );
    let current_turn = PlayerId::new(
        pj.get("currentTurn")
            .and_then(Json::as_u64)
            .unwrap_or(0) as u8,
    );
    let phase = match pj.get("phase").and_then(Json::as_str) {
        Some("CutWindow") => PublicPhase::CutWindow,
        Some("Terminal") => PublicPhase::Terminal,
        _ => PublicPhase::Playing,
    };

    let mut hand_counts = [0u8; 4];
    if let Some(arr) = pj.get("handCounts").and_then(Json::as_arr) {
        for i in 0..4.min(arr.len()) {
            hand_counts[i] = arr[i].as_u64().unwrap_or(0) as u8;
        }
    }

    let mut finished_order = Vec::new();
    if let Some(arr) = pj.get("finishedOrder").and_then(Json::as_arr) {
        for item in arr {
            if let Some(s) = item.as_u64() {
                finished_order.push(PlayerId::new(s as u8));
            }
        }
    }

    let played_cards_mask = CardMask(
        pj.get("playedCardsMask")
            .and_then(Json::as_u64)
            .unwrap_or(0)
            & FULL_DECK_MASK,
    );

    let current_trick = match pj.get("currentTrick") {
        Some(Json::Null) | None => None,
        Some(tj) => {
            let combo = tj
                .get("combo")
                .ok_or_else(|| "missing trick combo".to_string())
                .and_then(decode_combo)?;
            let last_player = PlayerId::new(
                tj.get("lastPlayer")
                    .and_then(Json::as_u64)
                    .unwrap_or(0) as u8,
            );
            let passed_mask = tj.get("passedMask").and_then(Json::as_u64).unwrap_or(0) as u8;
            let pending_cut = match tj.get("pendingCut") {
                Some(Json::Null) | None => None,
                Some(pcj) => Some(tienlen_core::PendingCut {
                    current_victim: PlayerId::new(
                        pcj.get("currentVictim").and_then(Json::as_u64).unwrap_or(0) as u8,
                    ),
                    current_cutter: PlayerId::new(
                        pcj.get("currentCutter").and_then(Json::as_u64).unwrap_or(0) as u8,
                    ),
                    accumulated_penalty: pcj
                        .get("accumulatedPenalty")
                        .and_then(Json::as_i32)
                        .unwrap_or(0),
                }),
            };
            let combo_seq = tj.get("comboSeq").and_then(Json::as_u64).unwrap_or(1) as u16;
            Some(PublicTrickState {
                combo,
                last_player,
                passed_mask,
                pending_cut,
                combo_seq,
            })
        }
    };

    let mut public_scores_delta = [0i32; 4];
    if let Some(arr) = pj.get("publicScoresDelta").and_then(Json::as_arr) {
        for i in 0..4.min(arr.len()) {
            public_scores_delta[i] = arr[i].as_i32().unwrap_or(0);
        }
    }

    let mut event_history = Vec::new();
    if let Some(arr) = pj.get("eventHistory").and_then(Json::as_arr) {
        for evj in arr {
            event_history.push(decode_public_event(evj)?);
        }
    }

    let public = PublicObservation {
        config,
        is_first_game,
        starting_player,
        current_turn,
        phase,
        hand_counts,
        finished_order,
        played_cards_mask,
        current_trick,
        public_scores_delta,
        event_history,
    };

    let legal_actions = legal_actions_from_view(viewer, my_hand, &public);
    Ok(AiView {
        viewer,
        my_hand,
        public,
        legal_actions,
    })
}

fn decode_public_event(j: &Json) -> Result<PublicEvent, String> {
    match j.get("type").and_then(Json::as_str) {
        Some("ComboPlayed") => Ok(PublicEvent::ComboPlayed {
            player: PlayerId::new(j.get("player").and_then(Json::as_u64).unwrap_or(0) as u8),
            combo: decode_combo(j.get("combo").ok_or("missing combo")?)?,
            is_cut: j.get("isCut").and_then(Json::as_bool).unwrap_or(false),
        }),
        Some("Passed") => Ok(PublicEvent::Passed {
            player: PlayerId::new(j.get("player").and_then(Json::as_u64).unwrap_or(0) as u8),
        }),
        Some("CutSettled") => Ok(PublicEvent::CutSettled {
            victim: PlayerId::new(j.get("victim").and_then(Json::as_u64).unwrap_or(0) as u8),
            cutter: PlayerId::new(j.get("cutter").and_then(Json::as_u64).unwrap_or(0) as u8),
            amount: j.get("amount").and_then(Json::as_i32).unwrap_or(0),
        }),
        Some("TrickWon") => Ok(PublicEvent::TrickWon {
            trick_winner: PlayerId::new(
                j.get("trickWinner").and_then(Json::as_u64).unwrap_or(0) as u8,
            ),
            next_leader: PlayerId::new(
                j.get("nextLeader").and_then(Json::as_u64).unwrap_or(0) as u8,
            ),
        }),
        Some("PlayerFinished") => Ok(PublicEvent::PlayerFinished {
            player: PlayerId::new(j.get("player").and_then(Json::as_u64).unwrap_or(0) as u8),
            placement: j.get("placement").and_then(Json::as_u64).unwrap_or(1) as u8,
        }),
        Some("ToiTrangWon") => Ok(PublicEvent::ToiTrangWon {
            winner: PlayerId::new(j.get("winner").and_then(Json::as_u64).unwrap_or(0) as u8),
            kind: decode_toi_trang_kind(
                j.get("kind").and_then(Json::as_str).unwrap_or("SixPairs"),
            ),
            revealed_hand: CardMask(
                j.get("revealedHand").and_then(Json::as_u64).unwrap_or(0) & FULL_DECK_MASK,
            ),
        }),
        _ => Err("unknown PublicEvent".into()),
    }
}

fn decode_toi_trang_kind(s: &str) -> ToiTrangKind {
    match s {
        "SixConsecutivePairs" => ToiTrangKind::SixConsecutivePairs,
        "FourTwos" => ToiTrangKind::FourTwos,
        "DragonStraight" => ToiTrangKind::DragonStraight,
        "FiveConsecutivePairs" => ToiTrangKind::FiveConsecutivePairs,
        "FourThreesFirstGame" => ToiTrangKind::FourThreesFirstGame,
        "SameColor" => ToiTrangKind::SameColor,
        _ => ToiTrangKind::SixPairs,
    }
}

fn decode_drill_archetype(s: &str) -> Option<DrillArchetype> {
    match s {
        "PigWarfare" => Some(DrillArchetype::PigWarfare),
        "SuitMirrorClash" => Some(DrillArchetype::SuitMirrorClash),
        "OwnerCrossfire" => Some(DrillArchetype::OwnerCrossfire),
        "MidRankStraightStorm" => Some(DrillArchetype::MidRankStraightStorm),
        "PassTrapDiscipline" => Some(DrillArchetype::PassTrapDiscipline),
        "EnduranceSequence" => Some(DrillArchetype::EnduranceSequence),
        _ => None,
    }
}

fn decode_user_profile(j: &Json) -> UserMemoryProfile {
    let mut p = UserMemoryProfile::default();
    if let Some(arr) = j.get("errorEma").and_then(Json::as_arr) {
        for i in 0..6.min(arr.len()) {
            if let Some(v) = arr[i].as_f32() {
                p.error_ema[i] = v.clamp(0.0, 1.0);
            }
        }
    }
    if let Some(arr) = j.get("suitErrorEma").and_then(Json::as_arr) {
        for i in 0..3.min(arr.len()) {
            if let Some(v) = arr[i].as_f32() {
                p.suit_error_ema[i] = v.clamp(0.0, 1.0);
            }
        }
    }
    if let Some(arr) = j.get("relativeSeatErrorEma").and_then(Json::as_arr) {
        for i in 0..4.min(arr.len()) {
            if let Some(v) = arr[i].as_f32() {
                p.relative_seat_error_ema[i] = v.clamp(0.0, 1.0);
            }
        }
    }
    if let Some(arr) = j.get("phaseErrorEma").and_then(Json::as_arr) {
        for i in 0..3.min(arr.len()) {
            if let Some(v) = arr[i].as_f32() {
                p.phase_error_ema[i] = v.clamp(0.0, 1.0);
            }
        }
    }
    p
}

fn decode_probe_answer(j: &Json) -> Result<ProbeAnswer, String> {
    match j.get("type").and_then(Json::as_str) {
        Some("SuitMask") => Ok(ProbeAnswer::SuitMask(
            j.get("suitMask").and_then(Json::as_u64).unwrap_or(0) as u8,
        )),
        Some("Count") => Ok(ProbeAnswer::Count(
            j.get("count").and_then(Json::as_u64).unwrap_or(0) as u8,
        )),
        Some("BombMaskAndSeat") => Ok(ProbeAnswer::BombMaskAndSeat {
            bomb_kinds_mask: j
                .get("bombKindsMask")
                .and_then(Json::as_u64)
                .unwrap_or(0) as u8,
            cutter_seat: j
                .get("cutterSeat")
                .and_then(Json::as_u64)
                .map(|s| PlayerId::new(s as u8)),
        }),
        Some("Seat") => Ok(ProbeAnswer::Seat(PlayerId::new(
            j.get("seat").and_then(Json::as_u64).unwrap_or(0) as u8,
        ))),
        Some("SeatMask") => Ok(ProbeAnswer::SeatMask(
            j.get("seatMask").and_then(Json::as_u64).unwrap_or(0) as u8,
        )),
        Some("Bool") => Ok(ProbeAnswer::Bool(
            j.get("value").and_then(Json::as_bool).unwrap_or(false),
        )),
        Some("CardId") => Ok(ProbeAnswer::CardId(
            j.get("cardId").and_then(Json::as_u64).unwrap_or(0) as u8,
        )),
        Some("SubsetMask") => Ok(ProbeAnswer::SubsetMask(
            j.get("subsetMask").and_then(Json::as_u64).unwrap_or(0) as u8,
        )),
        Some("EarlierCardChoice") => Ok(ProbeAnswer::EarlierCardChoice(
            j.get("choice").and_then(Json::as_u64).unwrap_or(0) as u8,
        )),
        Some("OrderedTrickSteps") => {
            let arr = j
                .get("indices")
                .and_then(Json::as_arr)
                .ok_or("missing indices")?;
            let indices = arr
                .iter()
                .filter_map(Json::as_u64)
                .map(|v| v as u8)
                .collect();
            Ok(ProbeAnswer::OrderedTrickSteps(indices))
        }
        _ => Err("invalid ProbeAnswer".into()),
    }
}

// ============================================================================
// JSON Encoding Helpers
// ============================================================================

fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    push_json_str(&mut out, s);
    out
}

fn encode_i32_4(out: &mut String, v: [i32; 4]) {
    let _ = write!(out, "[{},{},{},{}]", v[0], v[1], v[2], v[3]);
}

fn encode_u8_4(out: &mut String, v: [u8; 4]) {
    let _ = write!(out, "[{},{},{},{}]", v[0], v[1], v[2], v[3]);
}

fn encode_mask_4(out: &mut String, v: [CardMask; 4]) {
    let _ = write!(out, "[{},{},{},{}]", v[0].0, v[1].0, v[2].0, v[3].0);
}

fn encode_combo(out: &mut String, c: Combo) {
    out.push_str("{\"kind\":");
    match c.kind {
        ComboKind::Single => out.push_str("{\"type\":\"Single\"}"),
        ComboKind::Pair => out.push_str("{\"type\":\"Pair\"}"),
        ComboKind::Triple => out.push_str("{\"type\":\"Triple\"}"),
        ComboKind::Quad => out.push_str("{\"type\":\"Quad\"}"),
        ComboKind::Straight(len) => {
            let _ = write!(out, "{{\"type\":\"Straight\",\"len\":{len}}}");
        }
        ComboKind::ConsecutivePairs(n) => {
            let _ = write!(out, "{{\"type\":\"ConsecutivePairs\",\"numPairs\":{n}}}");
        }
    }
    let _ = write!(out, ",\"mask\":{},\"highCard\":{}}}", c.mask.0, c.high_card);
}

fn encode_action(out: &mut String, act: Action) {
    match act {
        Action::Play(c) => {
            out.push_str("{\"type\":\"Play\",\"combo\":");
            encode_combo(out, c);
            out.push('}');
        }
        Action::Pass => out.push_str("{\"type\":\"Pass\"}"),
        Action::DeclineCutWindow => out.push_str("{\"type\":\"DeclineCutWindow\"}"),
    }
}

fn encode_search_stats(out: &mut String, stats: &AiSearchStats) {
    let solver = match stats.solver_used {
        SolverKind::ForcedWin => "ForcedWin",
        SolverKind::EndgameAlphaBeta => "EndgameAlphaBeta",
        SolverKind::EndgameMaxN => "EndgameMaxN",
        SolverKind::Ismcts => "ISMCTS",
    };
    let _ = write!(
        out,
        "{{\"iterations\":{},\"determinizations\":{},\"solverUsed\":\"{solver}\",\"elapsedMs\":{},\"rootTopMoves\":[",
        stats.iterations, stats.determinizations, stats.elapsed_ms
    );
    for (i, mv) in stats.root_top_moves.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"action\":");
        encode_action(out, mv.action);
        let _ = write!(out, ",\"visits\":{},\"meanValue\":{:.4}}}", mv.visits, mv.mean_value);
    }
    out.push_str("]}");
}

fn encode_rule_config(out: &mut String, c: &RuleConfig) {
    let gm = match c.game_mode {
        GameMode::DemLa => "DemLa",
        GameMode::NhatNhiBaBet => "NhatNhiBaBet",
    };
    let _ = write!(
        out,
        "{{\"gameMode\":\"{gm}\",\"mustPlay3SpadesFirstGame\":{},\"forbidEndingWith2\":{},\"fourPairsNoTurnNeeded\":{},\"enableToiTrang\":{},\"toiTrangQuad3FirstGame\":{},\"toiTrangSameColor\":{},\"penalties\":{{\"black2\":{},\"red2\":{},\"threePairs\":{},\"quad\":{},\"fourPairs\":{},\"fivePairs\":{},\"sixPairs\":{}}}}}",
        c.must_play_3_spades_first_game,
        c.forbid_ending_with_2,
        c.four_pairs_no_turn_needed,
        c.enable_toi_trang,
        c.toi_trang_quad_3_first_game,
        c.toi_trang_same_color,
        c.penalties.black_2,
        c.penalties.red_2,
        c.penalties.three_pairs,
        c.penalties.quad,
        c.penalties.four_pairs,
        c.penalties.five_pairs,
        c.penalties.six_pairs
    );
}

fn encode_public_observation(out: &mut String, p: &PublicObservation) {
    let phase = match p.phase {
        PublicPhase::Playing => "Playing",
        PublicPhase::CutWindow => "CutWindow",
        PublicPhase::Terminal => "Terminal",
    };
    out.push_str("{\"config\":");
    encode_rule_config(out, &p.config);
    let _ = write!(
        out,
        ",\"isFirstGame\":{},\"startingPlayer\":{},\"currentTurn\":{},\"phase\":\"{phase}\",\"handCounts\":",
        p.is_first_game,
        p.starting_player.index(),
        p.current_turn.index()
    );
    encode_u8_4(out, p.hand_counts);
    out.push_str(",\"finishedOrder\":[");
    for (i, &seat) in p.finished_order.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{}", seat.index());
    }
    let _ = write!(out, "],\"playedCardsMask\":{},\"currentTrick\":", p.played_cards_mask.0);
    match p.current_trick {
        None => out.push_str("null"),
        Some(t) => {
            out.push_str("{\"combo\":");
            encode_combo(out, t.combo);
            let _ = write!(
                out,
                ",\"lastPlayer\":{},\"passedMask\":{},\"pendingCut\":",
                t.last_player.index(),
                t.passed_mask
            );
            match t.pending_cut {
                None => out.push_str("null"),
                Some(pc) => {
                    let _ = write!(
                        out,
                        "{{\"currentVictim\":{},\"currentCutter\":{},\"accumulatedPenalty\":{}}}",
                        pc.current_victim.index(),
                        pc.current_cutter.index(),
                        pc.accumulated_penalty
                    );
                }
            }
            let _ = write!(out, ",\"comboSeq\":{}}}", t.combo_seq);
        }
    }
    out.push_str(",\"publicScoresDelta\":");
    encode_i32_4(out, p.public_scores_delta);
    out.push_str(",\"eventHistory\":[");
    for (i, ev) in p.event_history.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        encode_public_event(out, ev);
    }
    out.push_str("]}");
}

fn encode_public_event(out: &mut String, ev: &PublicEvent) {
    match *ev {
        PublicEvent::ComboPlayed {
            player,
            combo,
            is_cut,
        } => {
            let _ = write!(out, "{{\"type\":\"ComboPlayed\",\"player\":{},\"combo\":", player.index());
            encode_combo(out, combo);
            let _ = write!(out, ",\"isCut\":{is_cut}}}");
        }
        PublicEvent::Passed { player } => {
            let _ = write!(out, "{{\"type\":\"Passed\",\"player\":{}}}", player.index());
        }
        PublicEvent::CutSettled {
            victim,
            cutter,
            amount,
        } => {
            let _ = write!(
                out,
                "{{\"type\":\"CutSettled\",\"victim\":{},\"cutter\":{},\"amount\":{amount}}}",
                victim.index(),
                cutter.index()
            );
        }
        PublicEvent::TrickWon {
            trick_winner,
            next_leader,
        } => {
            let _ = write!(
                out,
                "{{\"type\":\"TrickWon\",\"trickWinner\":{},\"nextLeader\":{}}}",
                trick_winner.index(),
                next_leader.index()
            );
        }
        PublicEvent::PlayerFinished { player, placement } => {
            let _ = write!(
                out,
                "{{\"type\":\"PlayerFinished\",\"player\":{},\"placement\":{placement}}}",
                player.index()
            );
        }
        PublicEvent::ToiTrangWon {
            winner,
            kind,
            revealed_hand,
        } => {
            let k = match kind {
                ToiTrangKind::SixConsecutivePairs => "SixConsecutivePairs",
                ToiTrangKind::FourTwos => "FourTwos",
                ToiTrangKind::DragonStraight => "DragonStraight",
                ToiTrangKind::FiveConsecutivePairs => "FiveConsecutivePairs",
                ToiTrangKind::SixPairs => "SixPairs",
                ToiTrangKind::FourThreesFirstGame => "FourThreesFirstGame",
                ToiTrangKind::SameColor => "SameColor",
            };
            let _ = write!(
                out,
                "{{\"type\":\"ToiTrangWon\",\"winner\":{},\"kind\":\"{k}\",\"revealedHand\":{}}}",
                winner.index(),
                revealed_hand.0
            );
        }
    }
}

fn encode_ai_view(out: &mut String, v: &AiView) {
    let _ = write!(
        out,
        "{{\"viewer\":{},\"myHand\":{},\"public\":",
        v.viewer.index(),
        v.my_hand.0
    );
    encode_public_observation(out, &v.public);
    out.push_str(",\"legalActions\":[");
    for (i, &act) in v.legal_actions.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        encode_action(out, act);
    }
    out.push_str("]}");
}

fn encode_hud_contract(out: &mut String, h: &CombatHudContract) {
    let disp = match h.opponent_display {
        OpponentCardDisplay::PhysicalStackOnly => "PhysicalStackOnly",
        OpponentCardDisplay::BlankHiddenStack => "BlankHiddenStack",
    };
    let fb = match h.probe_feedback {
        ProbeFeedbackTiming::DeferredPostMatch => "DeferredPostMatch",
        ProbeFeedbackTiming::ImmediateCorrection => "ImmediateCorrection",
    };
    out.push_str("{");
    let _ = write!(
        out,
        "\"showHudCardCounters\":{},\"showPlayedCardLog\":{},\"showLiveMemoryTracker\":{},\"showCountHintBadges\":{},\"showPassOrBombBadges\":{},\"opponentDisplay\":\"{disp}\",\"trickClearDelayMs\":",
        h.show_hud_card_counters,
        h.show_played_card_log,
        h.show_live_memory_tracker,
        h.show_count_hint_badges,
        h.show_pass_or_bomb_badges
    );
    match h.trick_clear_delay_ms {
        Some(ms) => {
            let _ = write!(out, "{ms}");
        }
        None => out.push_str("null"),
    }
    let _ = write!(
        out,
        ",\"strictBlindProbeHand\":{},\"probeFeedback\":\"{fb}\"}}",
        h.strict_blind_probe_hand
    );
}

fn encode_human_snapshot(out: &mut String, s: &TableSession) {
    let hv = s.game.ai_view(s.human_seat);
    let status = if s.game.is_terminal() {
        "Terminal"
    } else if s.pending_probe.is_some() {
        "ProbeActive"
    } else {
        "Active"
    };
    let _ = write!(
        out,
        "{{\"humanSeat\":{},\"myHand\":{},\"public\":",
        hv.viewer.index(),
        hv.my_hand.0
    );
    encode_public_observation(out, &hv.public);
    out.push_str(",\"legalActions\":[");
    for (i, &act) in hv.legal_actions.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        encode_action(out, act);
    }
    out.push_str("],\"hudContract\":");
    encode_hud_contract(out, &s.memory.config.hud_contract);
    let _ = write!(out, ",\"engineStatus\":\"{status}\",\"roundScores\":");
    match s.game.round_scores() {
        Some(sc) => encode_i32_4(out, sc),
        None => out.push_str("null"),
    }
    out.push_str(",\"fullDealHands\":");
    match s.game.reveal_hands_if_terminal() {
        Some(hands) => encode_mask_4(out, hands),
        None => out.push_str("null"),
    }
    out.push('}');
}

fn encode_probe_instance(out: &mut String, p: &ProbeInstance, mode: AssistanceMode) {
    let kind = match p.kind {
        ProbeKind::MissingSuitRecall => "MissingSuitRecall",
        ProbeKind::UnseenCountRecall => "UnseenCountRecall",
        ProbeKind::BombAndCutHistory => "BombAndCutHistory",
        ProbeKind::OwnerAttribution => "OwnerAttribution",
        ProbeKind::DeadCardInference => "DeadCardInference",
        ProbeKind::PassSignalInference => "PassSignalInference",
        ProbeKind::CardPresenceSet => "CardPresenceSet",
        ProbeKind::FinishRecall => "FinishRecall",
        ProbeKind::RelativeOrderPair => "RelativeOrderPair",
        ProbeKind::TrickSequenceReconstruction => "TrickSequenceReconstruction",
    };
    let win = match p.window {
        TriggerWindow::TrickBoundary => "TrickBoundary",
        TriggerWindow::HighImpactPlay => "HighImpactPlay",
        TriggerWindow::PassWave => "PassWave",
        TriggerWindow::HumanTurnAnchor => "HumanTurnAnchor",
    };
    let _ = write!(
        out,
        "{{\"probeId\":{},\"kind\":\"{kind}\",\"firedAtEventSeq\":{},\"lastRelevantEventSeq\":{},\"playedCardsAtFire\":{},\"window\":\"{win}\",\"payload\":",
        p.probe_id,
        p.fired_at_event_seq,
        p.last_relevant_event_seq,
        p.played_cards_at_fire
    );
    encode_probe_payload(out, &p.payload);
    if mode == AssistanceMode::DrillFocused {
        out.push_str(",\"expected\":");
        encode_probe_answer(out, &p.expected);
    }
    let _ = write!(out, ",\"timeoutMs\":{}}}", p.timeout_ms);
}

fn encode_probe_payload(out: &mut String, payload: &ProbePayload) {
    match payload {
        ProbePayload::MissingSuit { rank, polarity } => {
            let pol = match polarity {
                QueryPolarity::Unseen => "Unseen",
                QueryPolarity::Played => "Played",
            };
            let _ = write!(out, "{{\"type\":\"MissingSuit\",\"rank\":{rank},\"polarity\":\"{pol}\"}}");
        }
        ProbePayload::UnseenRankCount { rank } => {
            let _ = write!(out, "{{\"type\":\"UnseenRankCount\",\"rank\":{rank}}}");
        }
        ProbePayload::FinishPlace { placement } => {
            let _ = write!(out, "{{\"type\":\"FinishPlace\",\"placement\":{placement}}}");
        }
        ProbePayload::RemainingPlayers => out.push_str("{\"type\":\"RemainingPlayers\"}"),
        ProbePayload::OpponentCardCount { seat } => {
            let _ = write!(out, "{{\"type\":\"OpponentCardCount\",\"seat\":{}}}", seat.index());
        }
        ProbePayload::BombHistory { ask_cutter_seat } => {
            let _ = write!(out, "{{\"type\":\"BombHistory\",\"askCutterSeat\":{ask_cutter_seat}}}");
        }
        ProbePayload::OwnerAttribution { card_id } => {
            let _ = write!(out, "{{\"type\":\"OwnerAttribution\",\"cardId\":{card_id}}}");
        }
        ProbePayload::Tactical { code, prompt, options, .. } => {
            let _ = write!(out, "{{\"type\":\"Tactical\",\"code\":{code},\"prompt\":");
            push_json_str(out, prompt);
            out.push_str(",\"options\":[");
            for (i, option) in options.iter().enumerate() {
                if i > 0 { out.push(','); }
                push_json_str(out, option);
            }
            out.push_str("]}");
        }
        ProbePayload::CanBeat { target } => {
            out.push_str("{\"type\":\"CanBeat\",\"target\":");
            encode_combo(out, *target);
            out.push('}');
        }
        ProbePayload::PairOdds { rank } => {
            let _ = write!(out, "{{\"type\":\"PairOdds\",\"rank\":{rank}}}");
        }
        ProbePayload::DeadCardQuad { rank } => {
            let _ = write!(out, "{{\"type\":\"DeadCardQuad\",\"rank\":{rank}}}");
        }
        ProbePayload::DeadCardStraight { start_rank, len } => {
            let _ = write!(out, "{{\"type\":\"DeadCardStraight\",\"startRank\":{start_rank},\"len\":{len}}}");
        }
        ProbePayload::DeadCardConsecutivePairs {
            start_rank,
            num_pairs,
        } => {
            let _ = write!(
                out,
                "{{\"type\":\"DeadCardConsecutivePairs\",\"startRank\":{start_rank},\"numPairs\":{num_pairs}}}"
            );
        }
        ProbePayload::HighestUnseenBoss => out.push_str("{\"type\":\"HighestUnseenBoss\"}"),
        ProbePayload::PassOnCombo {
            trick_index,
            facing_combo,
        } => {
            let _ = write!(out, "{{\"type\":\"PassOnCombo\",\"trickIndex\":{trick_index},\"facingCombo\":");
            encode_combo(out, *facing_combo);
            out.push('}');
        }
        ProbePayload::CurrentTrickPassLock { trick_index } => {
            let _ = write!(out, "{{\"type\":\"CurrentTrickPassLock\",\"trickIndex\":{trick_index}}}");
        }
        ProbePayload::CardPresenceSet { cards } => {
            let _ = write!(
                out,
                "{{\"type\":\"CardPresenceSet\",\"cards\":[{},{},{},{}]}}",
                cards[0], cards[1], cards[2], cards[3]
            );
        }
        ProbePayload::RelativeOrderPair { card_a, card_b } => {
            let _ = write!(
                out,
                "{{\"type\":\"RelativeOrderPair\",\"cardA\":{card_a},\"cardB\":{card_b}}}"
            );
        }
        ProbePayload::TrickSequence {
            trick_index,
            candidate_chips,
        } => {
            let _ = write!(
                out,
                "{{\"type\":\"TrickSequence\",\"trickIndex\":{trick_index},\"candidateChips\":["
            );
            for (i, st) in candidate_chips.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                match *st {
                    TrickStep::Play {
                        event_seq,
                        player,
                        combo,
                        is_cut,
                    } => {
                        let _ = write!(
                            out,
                            "{{\"type\":\"Play\",\"eventSeq\":{event_seq},\"player\":{},\"combo\":",
                            player.index()
                        );
                        encode_combo(out, combo);
                        let _ = write!(out, ",\"isCut\":{is_cut}}}");
                    }
                    TrickStep::Pass { event_seq, player } => {
                        let _ = write!(
                            out,
                            "{{\"type\":\"Pass\",\"eventSeq\":{event_seq},\"player\":{}}}",
                            player.index()
                        );
                    }
                }
            }
            out.push_str("]}");
        }
    }
}

fn encode_probe_answer(out: &mut String, ans: &ProbeAnswer) {
    match ans {
        ProbeAnswer::SuitMask(m) => {
            let _ = write!(out, "{{\"type\":\"SuitMask\",\"suitMask\":{m}}}");
        }
        ProbeAnswer::Count(c) => {
            let _ = write!(out, "{{\"type\":\"Count\",\"count\":{c}}}");
        }
        ProbeAnswer::BombMaskAndSeat {
            bomb_kinds_mask,
            cutter_seat,
        } => {
            let _ = write!(
                out,
                "{{\"type\":\"BombMaskAndSeat\",\"bombKindsMask\":{bomb_kinds_mask},\"cutterSeat\":{}}}",
                match cutter_seat {
                    Some(s) => s.index().to_string(),
                    None => "null".into(),
                }
            );
        }
        ProbeAnswer::Seat(s) => {
            let _ = write!(out, "{{\"type\":\"Seat\",\"seat\":{}}}", s.index());
        }
        ProbeAnswer::SeatMask(m) => {
            let _ = write!(out, "{{\"type\":\"SeatMask\",\"seatMask\":{m}}}");
        }
        ProbeAnswer::Bool(b) => {
            let _ = write!(out, "{{\"type\":\"Bool\",\"value\":{b}}}");
        }
        ProbeAnswer::CardId(id) => {
            let _ = write!(out, "{{\"type\":\"CardId\",\"cardId\":{id}}}");
        }
        ProbeAnswer::SubsetMask(m) => {
            let _ = write!(out, "{{\"type\":\"SubsetMask\",\"subsetMask\":{m}}}");
        }
        ProbeAnswer::EarlierCardChoice(c) => {
            let _ = write!(out, "{{\"type\":\"EarlierCardChoice\",\"choice\":{c}}}");
        }
        ProbeAnswer::OrderedTrickSteps(indices) => {
            out.push_str("{\"type\":\"OrderedTrickSteps\",\"indices\":[");
            for (i, &idx) in indices.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{idx}");
            }
            out.push_str("]}");
        }
    }
}

fn error_kind_name(k: MemoryErrorKind) -> &'static str {
    match k {
        MemoryErrorKind::MissedPig => "MissedPig",
        MemoryErrorKind::SuitConfusion => "SuitConfusion",
        MemoryErrorKind::OwnerAttributionError => "OwnerAttributionError",
        MemoryErrorKind::OrderSequenceError => "OrderSequenceError",
        MemoryErrorKind::PhantomCardRecall => "PhantomCardRecall",
        MemoryErrorKind::PassInferenceBlindness => "PassInferenceBlindness",
    }
}

fn encode_forensic_report(
    out: &mut String,
    r: &MatchForensicReport,
    public: &PublicObservation,
) {
    let am = match r.assistance_mode {
        AssistanceMode::CombatStandard => "CombatStandard",
        AssistanceMode::CombatProBlind => "CombatProBlind",
        AssistanceMode::DrillFocused => "DrillFocused",
    };
    let mode = if r.timed { "StrictTimed" } else { "UntimedPractice" };
    let gr = match r.grade {
        ForensicGrade::Unrated => "Unrated",
        ForensicGrade::SPlus => "S+",
        ForensicGrade::S => "S",
        ForensicGrade::A => "A",
        ForensicGrade::B => "B",
        ForensicGrade::C => "C",
        ForensicGrade::D => "D",
    };
    let _ = write!(
        out,
        "{{\"matchSeed\":{},\"level\":{},\"assistanceMode\":\"{am}\",\"rawAccuracyPct\":{:.2},\"latencyWeightedScore\":{:.2},\"medianLatencyMs\":{},\"scoringMode\":\"{mode}\",\"grade\":\"{gr}\",\"errorCounts\":[{},{},{},{},{},{}],\"suitConfusionBreakdown\":[{},{},{}],\"seatConfusionMatrix\":[",
        r.match_seed,
        r.level.as_u8(),
        r.raw_accuracy_pct,
        r.latency_weighted_score,
        r.median_latency_ms,
        r.error_counts[0],
        r.error_counts[1],
        r.error_counts[2],
        r.error_counts[3],
        r.error_counts[4],
        r.error_counts[5],
        r.suit_confusion_breakdown[0],
        r.suit_confusion_breakdown[1],
        r.suit_confusion_breakdown[2]
    );
    for (ri, row) in r.seat_confusion_matrix.iter().enumerate() {
        if ri > 0 {
            out.push(',');
        }
        let _ = write!(out, "[{},{},{},{}]", row[0], row[1], row[2], row[3]);
    }
    out.push_str("],\"phaseScores\":[");
    for (pi, ps) in r.phase_scores.iter().enumerate() {
        if pi > 0 {
            out.push(',');
        }
        match ps {
            None => out.push_str("null"),
            Some(st) => {
                let _ = write!(
                    out,
                    "{{\"probeCount\":{},\"rawAccuracyPct\":{:.2},\"weightedScore\":{:.2},\"medianLatencyMs\":{}}}",
                    st.probe_count, st.raw_accuracy_pct, st.weighted_score, st.median_latency_ms
                );
            }
        }
    }
    out.push_str("],\"retentionDecayIndex\":");
    match r.retention_decay_index {
        Some(v) => {
            let _ = write!(out, "{v:.2}");
        }
        None => out.push_str("null"),
    }
    out.push_str(",\"lagAccuracy\":[");
    for (li, la) in r.lag_accuracy.iter().enumerate() {
        if li > 0 {
            out.push(',');
        }
        match la {
            Some(v) => {
                let _ = write!(out, "{v:.2}");
            }
            None => out.push_str("null"),
        }
    }
    out.push_str("],\"probeAudits\":[");
    for (i, a) in r.probe_audits.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"probe\":");
        encode_probe_instance(out, &a.probe, AssistanceMode::DrillFocused);
        out.push_str(",\"userAnswer\":");
        match &a.user_answer {
            Some(ans) => encode_probe_answer(out, ans),
            None => out.push_str("null"),
        }
        let pb = match a.phase_bucket {
            PhaseBucket::Early => "Early",
            PhaseBucket::Mid => "Mid",
            PhaseBucket::Late => "Late",
        };
        let lb = match a.lag_bucket {
            LagBucket::Short => "Short",
            LagBucket::Medium => "Medium",
            LagBucket::Long => "Long",
        };
        let _ = write!(
            out,
            ",\"timedOut\":{},\"responseLatencyMs\":{},\"accuracyRatio\":{:.4},\"weightedScore\":{:.4},\"phaseBucket\":\"{pb}\",\"lagBucket\":\"{lb}\",\"primaryError\":",
            a.timed_out, a.response_latency_ms, a.accuracy_ratio, a.weighted_score
        );
        match a.primary_error {
            Some(e) => out.push_str(&quoted(error_kind_name(e))),
            None => out.push_str("null"),
        }
        out.push_str(",\"secondaryErrors\":[");
        for (si, &se) in a.secondary_errors.iter().enumerate() {
            if si > 0 {
                out.push(',');
            }
            out.push_str(&quoted(error_kind_name(se)));
        }
        out.push_str("],\"suitDetail\":");
        match a.suit_detail {
            Some(SuitConfusionDetail::SameColorRed) => out.push_str("\"SameColorRed\""),
            Some(SuitConfusionDetail::SameColorBlack) => out.push_str("\"SameColorBlack\""),
            Some(SuitConfusionDetail::CrossColor) => out.push_str("\"CrossColor\""),
            None => out.push_str("null"),
        }
        out.push_str(",\"phantomDetail\":");
        match a.phantom_detail {
            Some(PhantomDetail::FalseUnseen) => out.push_str("\"FalseUnseen\""),
            Some(PhantomDetail::FalsePlayed) => out.push_str("\"FalsePlayed\""),
            Some(PhantomDetail::TimedOutEmpty) => out.push_str("\"TimedOutEmpty\""),
            None => out.push_str("null"),
        }
        out.push('}');
    }
    out.push_str("],\"fullDealHands\":");
    match r.full_deal_hands {
        Some(h) => encode_mask_4(out, h),
        None => out.push_str("null"),
    }
    out.push_str(",\"tacticalBlindnessNotes\":[");
    for (i, n) in r.tactical_blindness_notes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"eventSeq\":{},\"trickIndex\":{},\"relatedError\":{},\"summary\":{}}}",
            n.event_seq,
            n.trick_index,
            quoted(error_kind_name(n.related_error)),
            quoted(&n.summary)
        );
    }
    out.push_str("],\"eventHistory\":[");
    for (i, ev) in public.event_history.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        encode_public_event(out, ev);
    }
    out.push_str("]}");
}
