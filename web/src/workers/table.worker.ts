/// <reference lib="webworker" />

import {
  AssistanceMode,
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

function post(msg: TableWorkerResponse): void {
  self.postMessage(msg);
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

self.onmessage = async (event: MessageEvent<TableWorkerRequest>) => {
  const msg = event.data;

  if (msg.type === 'INIT_WASM') {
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
      case 'START_ROUND': {
        activeAssistanceMode = msg.assistanceMode;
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
        activeSessionId = decoded.sessionId;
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
        const viewPtr = wasmExports.table_project_ai_view!(activeSessionId, msg.seat);
        const rawView = JSON.parse(decodeUtf8FromWasm(wasmExports, viewPtr));
        post({
          type: 'AI_VIEW_READY',
          requestId: msg.requestId,
          seat: msg.seat,
          view: sanitizeAiView(rawView),
          style: msg.style,
        });
        break;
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
          triggeredProbe?: ProbeInstance;
          terminal?: {
            roundScores: [number, number, number, number];
            forensicReport: MatchForensicReport;
            fullDealHands: [number, number, number, number];
          };
        };

        post({ type: 'TABLE_SNAPSHOT', snapshot: stepResult.snapshot });
        if (stepResult.triggeredProbe) {
          post({
            type: 'PROBE_TRIGGERED',
            probe: sanitizeProbeForMode(stepResult.triggeredProbe, activeAssistanceMode),
          });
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
        >;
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
};
