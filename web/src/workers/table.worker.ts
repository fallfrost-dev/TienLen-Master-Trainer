/// <reference lib="webworker" />

import {
  AssistanceMode,
  AiWorkerResponse,
  PlayerId,
  TABLE_SEATS,
  HumanTableSnapshot,
  MatchForensicReport,
  ProbeInstance,
  TableWorkerRequest,
  TableWorkerResponse,
  sanitizeAiView,
} from '../types/protocol.ts';
import {
  decodeUtf8FromWasm,
  encodeUtf8ToWasm,
  loadTienLenWasm,
  TienLenWasmExports,
} from './wasmLoader.ts';

/**
 * Authoritative GameSession + MemoryEngine Web Worker.
 * Holds private hands & sealed probe ground truths inside WASM memory away from the main UI thread.
 * Projects ONLY AiView(seat) when delegating decisions to ai.worker.ts.
 */

let wasmExports: TienLenWasmExports | null = null;
let activeSessionId: number | null = null;
let activeAssistanceMode: AssistanceMode = 'CombatStandard';
let lastWasmError = 'WASM Table/Memory engine not initialized yet.';

let behavior: import('../utils/behavior.ts').PlayerBehaviorProfile | undefined;
let original: number | null = null;
let roundToken = 0;
let aiPort: MessagePort;
let pending: { requestId: string; seat: PlayerId } | null = null;

function post(msg: TableWorkerResponse): void {
  self.postMessage({ ...msg, roundToken });
  if (msg.type === 'ROUND_TERMINAL' && original !== null && activeSessionId === original && wasmExports) {
    const start = performance.now();
    try {
      const result = JSON.parse(decodeUtf8FromWasm(wasmExports, wasmExports.analyze_game!(original)));
      if (!result.turns) throw Error(result.error);
      post({type:'REVIEW', turns:result.turns, elapsed:performance.now()-start});
    } catch (e) {
      post({type:'REVIEW', turns:[], elapsed:0, error:String(e)});
    }
  }
}

/**
 * Prevents mid-match probe answer leakage in CombatStandard & CombatProBlind.
 */
export function sanitizeProbeForMode(
  probe: ProbeInstance,
  mode: AssistanceMode,
): ProbeInstance {
  if (mode === 'DrillFocused') {
    return probe;
  }
  const { expected: _sealed, ...publicPrompt } = probe;
  return publicPrompt;
}

self.onmessage = (event: MessageEvent<TableWorkerRequest>) => handle(event.data);

async function handle(msg: TableWorkerRequest) {

  if (msg.type === 'INIT_WASM') {
    aiPort = msg.port;
    aiPort.onmessage = (event: MessageEvent<AiWorkerResponse>) => {
      const reply = event.data;
      if (reply.type !== 'ACTION_CHOSEN' && reply.type !== 'ERROR') return;
      if (!pending || pending.requestId !== reply.requestId) return;
      const { seat } = pending;
      pending = null;
      if (reply.type === 'ERROR') {
        post({ type: 'ERROR', message: reply.message });
        return;
      }
      void handle({
        type: 'APPLY_BOT_ACTION', seat, action: reply.action,
        nowMs: Math.round(performance.now()),
      });
    };
    const res = await loadTienLenWasm(msg.wasmUrl);
    if (!res.ok) {
      wasmExports = null;
      lastWasmError = res.reason;
      post({ type: 'WASM_UNAVAILABLE', error: res.reason, wasmUrl: res.wasmUrl });
      return;
    }

    if (!res.exports.table_create_session || !res.exports.table_project_ai_view) {
      const err = 'Loaded WASM binary missing table_create_session / table_project_ai_view exports.';
      wasmExports = null;
      lastWasmError = err;
      post({ type: 'WASM_UNAVAILABLE', error: err, wasmUrl: msg.wasmUrl });
      return;
    }

    wasmExports = res.exports;
    post({ type: 'READY', version: 'tienlen-wasm-m5b' });
    return;
  }

  if (!wasmExports) {
    post({
      type: 'ERROR',
      message: `Table/Memory engine unavailable (WASM not loaded): ${lastWasmError}`,
    });
    return;
  }

  try {
    switch (msg.type) {
      case 'REPLAY': {
        roundToken = msg.roundToken;
        pending = null;
        if (original === null) throw Error('Ván gốc đã hết hạn.');
        const result = JSON.parse(decodeUtf8FromWasm(wasmExports,
          wasmExports.table_replay!(original,msg.turnIndex,msg.seed)));
        if (result.error) throw Error(result.error);
        activeSessionId = result.sessionId;
        post({type:'TABLE_SNAPSHOT', snapshot:result.snapshot});
        break;
      }
      case 'START_ROUND': {
        roundToken = msg.roundToken;
        pending = null;
        activeSessionId = null;
        activeAssistanceMode = msg.assistanceMode;
        behavior = msg.behavior;
        const { ptr, len } = encodeUtf8ToWasm(wasmExports, msg);
        const sessionPtr = wasmExports.table_create_session!(ptr, len);
        if (wasmExports.dealloc) wasmExports.dealloc(ptr, len);
        const decoded = JSON.parse(decodeUtf8FromWasm(wasmExports, sessionPtr)) as {
          sessionId: number;
          snapshot: HumanTableSnapshot;
          error?: string;
        };
        if (decoded.error) {
          post({ type: 'ERROR', message: decoded.error });
          return;
        }
        original = activeSessionId = decoded.sessionId;
        post({ type: 'TABLE_SNAPSHOT', snapshot: decoded.snapshot });
        if (
          decoded.snapshot.engineStatus === 'Terminal' &&
          wasmExports.table_get_forensic_report
        ) {
          const repPtr = wasmExports.table_get_forensic_report(activeSessionId);
          const terminal = JSON.parse(decodeUtf8FromWasm(wasmExports, repPtr)) as {
            roundScores: [number, number, number, number];
            forensicReport: MatchForensicReport;
            fullDealHands: [number, number, number, number];
            error?: string;
          };
          if (!terminal.error) {
            post({
              type: 'ROUND_TERMINAL',
              roundScores: terminal.roundScores,
              forensicReport: terminal.forensicReport,
              fullDealHands: terminal.fullDealHands,
            });
          }
        }
        break;
      }

      case 'REQUEST_AI_VIEW': {
        if (activeSessionId === null) {
          post({ type: 'ERROR', message: 'No active table session.' });
          return;
        }
        // Non-candidates see the previous player during a private cut window.
        // Resolve the candidate here. No hand or silent decline crosses the UI.
        const seats: PlayerId[] = msg.masked ? [1, 2, 3] : [msg.seat];
        for (const seat of seats) {
          const ptr = wasmExports.table_project_ai_view!(activeSessionId, seat);
          const view = sanitizeAiView(JSON.parse(decodeUtf8FromWasm(wasmExports, ptr)));
          if (msg.masked && view.public.phase !== 'CutWindow') continue;
          if (view.public.currentTurn !== seat || !view.legalActions.length) continue;
          pending = { requestId: msg.requestId, seat };
          aiPort.postMessage({
            type: 'CHOOSE_ACTION', behavior, requestId: msg.requestId, view,
            style: TABLE_SEATS[seat].archetype, budgetMs: msg.budgetMs,
          });
          return;
        }
        throw new Error('Không tìm thấy lượt bot hợp lệ.');
      }

      case 'SUBMIT_HUMAN_ACTION':
      case 'APPLY_BOT_ACTION': {
        if (activeSessionId === null || !wasmExports.table_apply_action) {
          post({ type: 'ERROR', message: 'No active table session.' });
          return;
        }
        const { ptr, len } = encodeUtf8ToWasm(wasmExports, msg);
        const outPtr = wasmExports.table_apply_action(activeSessionId, ptr, len);
        if (wasmExports.dealloc) wasmExports.dealloc(ptr, len);
        const stepResult = JSON.parse(decodeUtf8FromWasm(wasmExports, outPtr)) as {
          snapshot: HumanTableSnapshot;
          error?: string;
          triggeredProbe?: ProbeInstance;
          terminal?: {
            roundScores: [number, number, number, number];
            forensicReport: MatchForensicReport;
            fullDealHands: [number, number, number, number];
          };
        };

        if (stepResult.error || !stepResult.snapshot) {
          throw new Error(stepResult.error ?? 'Thiếu trạng thái bàn bài.');
        }
        post({ type: 'TABLE_SNAPSHOT', snapshot: stepResult.snapshot });
        if (stepResult.triggeredProbe) {
          post({
            type: 'PROBE_TRIGGERED',
            probe: sanitizeProbeForMode(stepResult.triggeredProbe, activeAssistanceMode),
          });
        }
        if (!stepResult.terminal && msg.type==='SUBMIT_HUMAN_ACTION' && activeSessionId===original) {
          wasmExports.scan_latest?.(activeSessionId);
        }
        if (stepResult.terminal) {
          post({
            type: 'ROUND_TERMINAL',
            ...stepResult.terminal,
          });
        }
        break;
      }

      case 'SUBMIT_PROBE_ANSWER': {
        if (activeSessionId === null || !wasmExports.table_submit_probe) {
          post({ type: 'ERROR', message: 'No active table session.' });
          return;
        }
        const { ptr, len } = encodeUtf8ToWasm(wasmExports, msg);
        const outPtr = wasmExports.table_submit_probe(activeSessionId, ptr, len);
        if (wasmExports.dealloc) wasmExports.dealloc(ptr, len);
        const ack = JSON.parse(decodeUtf8FromWasm(wasmExports, outPtr)) as Extract<
          TableWorkerResponse,
          { type: 'PROBE_RECORDED' }
        > & { error?: string };
        if (ack.type !== 'PROBE_RECORDED' || ack.probeId !== msg.probeId) {
          throw new Error(ack.error ?? 'Phản hồi Probe không hợp lệ.');
        }
        // Strip immediateFeedback in Combat* modes as a secondary guardrail
        if (activeAssistanceMode !== 'DrillFocused') {
          post({
            type: 'PROBE_RECORDED',
            probeId: ack.probeId,
            latencyMs: ack.latencyMs,
          });
        } else {
          post(ack);
        }
        break;
      }

      case 'GET_FORENSIC_REPORT': {
        if (activeSessionId === null || !wasmExports.table_get_forensic_report) {
          post({ type: 'ERROR', message: 'No active table session.' });
          return;
        }
        const outPtr = wasmExports.table_get_forensic_report(activeSessionId);
        const terminal = JSON.parse(decodeUtf8FromWasm(wasmExports, outPtr)) as {
          roundScores: [number, number, number, number];
          forensicReport: MatchForensicReport;
          fullDealHands: [number, number, number, number];
        };
        post({ type: 'ROUND_TERMINAL', ...terminal });
        break;
      }
    }
  } catch (error) {
    post({
      type: 'ERROR',
      message: error instanceof Error ? error.message : String(error),
    });
  }
}
