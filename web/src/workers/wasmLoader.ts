/**
 * Shared WASM loader for Web Workers.
 * Validates WASM magic bytes (\0asm) so Vite's HTML SPA fallback does not cause cryptic errors
 * while tienlen_wasm.wasm is pending build in Milestone 5b.
 */

let deadline=Infinity;
export function startDecision(){deadline=performance.now()+600;}
export interface TienLenWasmExports {
  memory?: WebAssembly.Memory;
  // M5b C-ABI exports (optional check until tienlen-wasm is compiled)
  alloc?: (size: number) => number;
  dealloc?: (ptr: number, size: number) => void;
  ai_choose_action_json?: (ptr: number, len: number, budgetMs: number, style: number) => number;
  scan_latest?:(id:number)=>void;
  analyze_game?: (id:number)=>number;
  table_replay?: (id:number,index:number,seed:number)=>number;
  table_create_session?: (ptr: number, len: number) => number;
  table_apply_action?: (sessionId: number, ptr: number, len: number) => number;
  table_submit_probe?: (sessionId: number, ptr: number, len: number) => number;
  table_project_ai_view?: (sessionId: number, seat: number) => number;
  table_get_forensic_report?: (sessionId: number) => number;
}

export type WasmLoadResult =
  | { ok: true; instance: WebAssembly.Instance; exports: TienLenWasmExports }
  | { ok: false; reason: string; wasmUrl: string };

const WASM_MAGIC = [0x00, 0x61, 0x73, 0x6d] as const;

export async function loadTienLenWasm(wasmUrl: string): Promise<WasmLoadResult> {
  try {
    const response = await fetch(wasmUrl, { cache: 'default' });
    if (!response.ok) {
      return {
        ok: false,
        wasmUrl,
        reason: `WASM binary not found at ${wasmUrl} (HTTP ${response.status}). Pending M5b compilation.`,
      };
    }

    const buffer = await response.arrayBuffer();
    const header = new Uint8Array(buffer, 0, Math.min(4, buffer.byteLength));
    const hasMagic =
      header.length === 4 &&
      header[0] === WASM_MAGIC[0] &&
      header[1] === WASM_MAGIC[1] &&
      header[2] === WASM_MAGIC[2] &&
      header[3] === WASM_MAGIC[3];

    if (!hasMagic) {
      return {
        ok: false,
        wasmUrl,
        reason: `Invalid WASM payload at ${wasmUrl} (missing \\0asm header). Pending M5b compilation.`,
      };
    }

    const instantiated = await WebAssembly.instantiate(buffer, {env:{budget_expired:()=>Number(performance.now()>=deadline)}});
    return {
      ok: true,
      instance: instantiated.instance,
      exports: instantiated.instance.exports as unknown as TienLenWasmExports,
    };
  } catch (error) {
    const msg = error instanceof Error ? error.message : String(error);
    return {
      ok: false,
      wasmUrl,
      reason: `Unable to load WASM at ${wasmUrl}: ${msg}`,
    };
  }
}

export function encodeUtf8ToWasm(
  exports: TienLenWasmExports,
  payload: unknown,
): { ptr: number; len: number } {
  if (!exports.memory || !exports.alloc) {
    throw new Error('WASM module missing required memory/alloc C-ABI exports.');
  }
  const bytes = new TextEncoder().encode(JSON.stringify(payload));
  const ptr = exports.alloc(bytes.length);
  new Uint8Array(exports.memory.buffer, ptr, bytes.length).set(bytes);
  return { ptr, len: bytes.length };
}

export function decodeUtf8FromWasm(
  exports: TienLenWasmExports,
  packedPtrLen: number,
): string {
  if (!exports.memory) {
    throw new Error('WASM module missing memory export.');
  }
  // C-ABI length-prefixed buffer convention: first 4 bytes little-endian length at ptr
  const view = new DataView(exports.memory.buffer);
  const byteLen = view.getUint32(packedPtrLen, true);
  const bytes = new Uint8Array(exports.memory.buffer, packedPtrLen + 4, byteLen);
  return new TextDecoder().decode(bytes);
}
