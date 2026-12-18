use std::slice;

use tienlen_wasm::{
    ai_choose_action_json, alloc, dealloc, table_apply_action, table_create_session,
    table_get_forensic_report, table_project_ai_view, table_submit_probe,
};

fn read_wasm_str(ptr: *const u8) -> String {
    assert!(!ptr.is_null());
    let len_bytes = unsafe { slice::from_raw_parts(ptr, 4) };
    let len = u32::from_le_bytes([len_bytes[0], len_bytes[1], len_bytes[2], len_bytes[3]]) as usize;
    let payload = unsafe { slice::from_raw_parts(ptr.add(4), len) };
    String::from_utf8(payload.to_vec()).unwrap()
}

fn call_with_str<F>(input: &str, f: F) -> String
where
    F: FnOnce(*const u8, usize) -> *const u8,
{
    let bytes = input.as_bytes();
    let ptr = alloc(bytes.len());
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
    }
    let out_ptr = f(ptr, bytes.len());
    dealloc(ptr, bytes.len());
    read_wasm_str(out_ptr)
}

#[test]
fn test_wasm_c_abi_full_round_with_probes_and_isolated_ai() {
    let start_req = r#"{
        "type": "START_ROUND",
        "seed": 424242,
        "ruleConfig": {
            "gameMode": "DemLa",
            "mustPlay3SpadesFirstGame": true,
            "forbidEndingWith2": false,
            "fourPairsNoTurnNeeded": true,
            "enableToiTrang": false,
            "toiTrangQuad3FirstGame": false,
            "toiTrangSameColor": false,
            "penalties": { "black2": 3, "red2": 6, "threePairs": 6, "quad": 10, "fourPairs": 12, "fivePairs": 16, "sixPairs": 20 }
        },
        "memoryLevel": 3,
        "assistanceMode": "CombatStandard",
        "cadence": "Intensive",
        "timerPolicy": { "type": "StrictTimed", "autoSubmitOnExpire": true },
        "humanSeat": 0,
        "isFirstGame": true
    }"#;

    let created = call_with_str(start_req, |p, l| table_create_session(p, l));
    let parsed_created = tienlen_wasm::json::parse_json(&created).unwrap();
    let session_id = parsed_created.get("sessionId").unwrap().as_u64().unwrap() as u32;
    let mut snapshot = parsed_created.get("snapshot").unwrap().clone();

    let mut now_ms = 1000u64;
    let mut steps = 0usize;
    let mut probe_count = 0usize;

    while snapshot.get("engineStatus").unwrap().as_str().unwrap() != "Terminal" {
        assert!(steps < 300);
        let pub_obj = snapshot.get("public").unwrap();
        let turn = pub_obj.get("currentTurn").unwrap().as_u64().unwrap() as u32;

        let apply_req = if turn == 0 {
            // Human picks first legal action from snapshot
            let legals = snapshot.get("legalActions").unwrap().as_arr().unwrap();
            let first_act_json = &created_action_from_json(&legals[0]);
            format!(
                "{{\"type\":\"SUBMIT_HUMAN_ACTION\",\"action\":{},\"nowMs\":{}}}",
                first_act_json, now_ms
            )
        } else {
            // Bot receives ONLY sanitized AiView JSON from table_project_ai_view!
            let ai_view_str = read_wasm_str(table_project_ai_view(session_id, turn));
            let ai_resp_str = call_with_str(&ai_view_str, |p, l| {
                ai_choose_action_json(p, l, 150, turn % 3)
            });
            let ai_resp = tienlen_wasm::json::parse_json(&ai_resp_str).unwrap();
            assert!(ai_resp.get("error").is_none(), "AI error: {ai_resp_str}");
            let act_str = created_action_from_json(ai_resp.get("action").unwrap());
            format!(
                "{{\"type\":\"APPLY_BOT_ACTION\",\"seat\":{},\"action\":{},\"nowMs\":{}}}",
                turn, act_str, now_ms
            )
        };

        let step_resp_str = call_with_str(&apply_req, |p, l| table_apply_action(session_id, p, l));
        let step_resp = tienlen_wasm::json::parse_json(&step_resp_str).unwrap();
        assert!(step_resp.get("error").is_none(), "step error: {step_resp_str}");
        snapshot = step_resp.get("snapshot").unwrap().clone();

        if let Some(probe) = step_resp.get("triggeredProbe") {
            // CombatStandard MUST strip `expected` before sending to UI!
            assert!(
                probe.get("expected").is_none(),
                "CombatStandard leaked probe expected answer!"
            );
            let probe_id = probe.get("probeId").unwrap().as_u64().unwrap();
            let sub_req = format!(
                "{{\"type\":\"SUBMIT_PROBE_ANSWER\",\"probeId\":{},\"answer\":null,\"latencyMs\":2200,\"timedOut\":true}}",
                probe_id
            );
            let ack_str = call_with_str(&sub_req, |p, l| table_submit_probe(session_id, p, l));
            let ack = tienlen_wasm::json::parse_json(&ack_str).unwrap();
            assert!(ack.get("immediateFeedback").is_none());
            probe_count += 1;
        }

        now_ms += 300;
        steps += 1;
    }

    let forensic_str = read_wasm_str(table_get_forensic_report(session_id));
    let forensic = tienlen_wasm::json::parse_json(&forensic_str).unwrap();
    let scores = forensic.get("roundScores").unwrap().as_arr().unwrap();
    let sum: i32 = scores.iter().map(|v| v.as_i32().unwrap()).sum();
    assert_eq!(sum, 0);
    assert!(forensic.get("fullDealHands").is_some());
    assert!(forensic.get("forensicReport").is_some());
    assert!(probe_count <= 5);
}

fn created_action_from_json(j: &tienlen_wasm::json::Json) -> String {
    match j.get("type").and_then(|v| v.as_str()).unwrap() {
        "Pass" => "{\"type\":\"Pass\"}".into(),
        "DeclineCutWindow" => "{\"type\":\"DeclineCutWindow\"}".into(),
        "Play" => {
            let mask = j.get("combo").unwrap().get("mask").unwrap().as_u64().unwrap();
            format!("{{\"type\":\"Play\",\"combo\":{{\"mask\":{mask}}}}}")
        }
        other => panic!("unexpected action {other}"),
    }
}
