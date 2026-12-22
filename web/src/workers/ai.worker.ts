/// <reference lib="webworker" />

import {
  AiSearchStats,
  AiWorkerRequest,
  AiWorkerResponse,
  BotArchetype,
  sanitizeAiView,
} from '../types/protocol.ts';
import {
  decodeUtf8FromWasm,
  encodeUtf8ToWasm,
  loadTienLenWasm, startDecision,
  TienLenWasmExports,
} from './wasmLoader.ts';

/**
 * Dedicated Master AI Web Worker.
 * STRICT ANTI-CHEAT INVARIANT:
 *   - Accepts ONLY sanitized AiView (never GameState, hands[other], rngSeed, or MemoryConfig).
 *   - NEVER falls back to fake TypeScript heuristics; requires compiled tienlen_wasm.wasm.
 */

let touch=false;
let wasmExports: TienLenWasmExports | null = null;
let lastWasmError = 'WASM Master AI not initialized yet.';

const STYLE_CODE: Record<BotArchetype, number> = {
  TempoAssassin: 0,
  ControlTrap: 1,
  PredatorEV: 2,
};

function post(msg: AiWorkerResponse): void {
  self.postMessage(msg);
}

self.onmessage = async (event: MessageEvent<AiWorkerRequest>) => {
  const msg = event.data;

  if (msg.type === 'INIT_WASM') {
    touch=!!msg.touch;
    const port = msg.port;
    port.onmessage = (ev: MessageEvent<AiWorkerRequest>) => {
      choose(ev.data, (reply) => port.postMessage(reply));
    };
    const res = await loadTienLenWasm(msg.wasmUrl);
    if (!res.ok) {
      wasmExports = null;
      lastWasmError = res.reason;
      post({ type: 'WASM_UNAVAILABLE', error: res.reason, wasmUrl: res.wasmUrl });
      return;
    }

    if (!res.exports.ai_choose_action_json) {
      const err = 'Loaded WASM binary does not expose ai_choose_action_json C-ABI symbol.';
      wasmExports = null;
      lastWasmError = err;
      post({ type: 'WASM_UNAVAILABLE', error: err, wasmUrl: msg.wasmUrl });
      return;
    }

    wasmExports = res.exports;
    post({ type: 'READY', version: 'tienlen-wasm-m5b' });
    return;
  }

  choose(msg, post);
};

function choose(msg: AiWorkerRequest, post: (reply: AiWorkerResponse) => void) {
  if (msg.type === 'CHOOSE_ACTION') {
    if (!wasmExports || !wasmExports.ai_choose_action_json) {
      post({
        type: 'ERROR',
        requestId: msg.requestId,
        message: `Master AI unavailable (WASM not loaded): ${lastWasmError}`,
      });
      return;
    }

    try {
      const cleanView = sanitizeAiView(msg.view);
      const { ptr, len } = encodeUtf8ToWasm(wasmExports, {...cleanView,behavior:msg.behavior,
        mobile:touch || /iPhone|iPad|Android/.test(navigator.userAgent)});
      const start = performance.now();
      startDecision();
      const resultPtr = wasmExports.ai_choose_action_json(
        ptr,
        len,
        Math.max(10, Math.round(msg.budgetMs)),
        STYLE_CODE[msg.style],
      );
      if (wasmExports.dealloc) {
        wasmExports.dealloc(ptr, len);
      }

      const raw = decodeUtf8FromWasm(wasmExports, resultPtr);
      const parsed = JSON.parse(raw) as {
        action: Extract<AiWorkerResponse, { type: 'ACTION_CHOSEN' }>['action'];
        searchStats: AiSearchStats;
      };
      if (!parsed.action || !parsed.searchStats) throw new Error('Master AI returned no action');
      const elapsedMs = Math.round(performance.now() - start);

      post({
        type: 'ACTION_CHOSEN',
        requestId: msg.requestId,
        action: parsed.action,
        searchStats: {
          ...parsed.searchStats,
          elapsedMs: parsed.searchStats.elapsedMs || elapsedMs,
        },
      });
    } catch (error) {
      post({
        type: 'ERROR',
        requestId: msg.requestId,
        message: error instanceof Error ? error.message : String(error),
      });
    }
  }
}
