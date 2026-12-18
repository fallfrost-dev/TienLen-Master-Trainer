# TienLen-Master-Trainer — Minimalist High-Craft UI & UX Architecture

> Derived from **Qiaomu UI Learn** style signals (`Minimalism`, `Swiss Style`, `Dark Mode Analytics`) and accessible component patterns (`Tabs`, `Dialog/Sheet`, `Focus Ring :focus-visible`, `Badge/Chip/Pill`, `Toast`).
> Priority principle: **Zero visual clutter, zero AI slop, absolute focus on competitive card reading and memory training.**

---

## 1. Visual Language & Design Tokens

- **Aesthetic Direction:** *Obsidian Tactical Table* — dark monochrome felt/slate surfaces (`#0B0E11` canvas, `#12161B` elevated table/cards, `#191F26` interactive surface, `1px solid #242C36` hairline borders) paired with razor-sharp Swiss typographic hierarchy and **one surgical accent** (`#E5A93C` tournament gold for active turn/action; `#E5484D` crimson exclusively for `♥/♦` suit pips and critical memory errors; `#30A46C` emerald exclusively for verified memory recall & positive EV).
- **Typography:**
  - UI & Headers: `Inter` / system geometric sans, tight tabular alignment (`font-variant-numeric: tabular-nums`) for card counts, timers, and EV scores.
  - Telemetry / Card Indices / Probe Sequences: `JetBrains Mono` / `ui-monospace` so rank (`3..2`), suit (`♠ ♣ ♦ ♥`), and turn timestamps never jitter horizontally.
- **Playing Card Craft (Tactile & Scannable):**
  - Clean ivory card stock (`#F6F4EF` with `#14171C` black pips for `♠/♣` and `#C82838` crimson pips for `♦/♥`), subtle `1px` edge bevel (`rgba(0,0,0,0.16)`), zero cartoony gradients or neon glow.
  - Selected cards lift smoothly `14px` along Y with crisp `#E5A93C` 2px focus/selection ring; illegal-to-beat candidates subtly dim only when *Training Aid* is enabled (NEVER in *No-Assistance Combat Mode*!).
  - `prefers-reduced-motion`: disables card slide/lift spring transitions and flips cleanly with instant opacity/position updates.

---

## 2. Core Screens & Cognitive Layout (`role="tablist"`)

Three focused top-level workspaces (max 3 tabs, keyboard `ArrowLeft`/`ArrowRight` accessible):

1. **Arena (Đấu Trường & Thực Chiến)**
   - **75%+ viewport dedicated to the 4-seat tactical table** (`Top: Predator`, `Left: Tempo`, `Right: Control`, `Bottom: Human`).
   - Each bot seat displays ONLY: Bot Name + Tactical Archetype Pill (`Tempo` / `Control` / `Predator`), remaining card back fan + `tabular-nums` count (hidden/ambiguous toggleable in *Strict Blank Back* Pro setting), and last action badge (`Bỏ lượt` / played combo).
   - **No-Assistance Combat Mode (`Thực chiến không trợ giúp`):**
     - Strips away all live card-tracker grids, played-card history logs, remaining-2 indicators, and legal-move highlighting.
     - Table discards stack naturally (or fade after current trick closes, matching real-world table memory constraints!).
     - All events are recorded silently into the Rust/WASM telemetry ring buffer for post-match audit.
   - **In-Game Random Memory Probe (`<dialog>.showModal()`):**
     - Interrupts cleanly at unpredictable trick/play checkpoints (scheduled by `tienlen-memory`).
     - Pauses game clock, blurs table backdrop (`backdrop-filter: blur(8px)` + inert table) so the player **cannot peek at trick remnants**, presents a level-specific recall prompt (e.g., Level 1: *"Trong 4 lá Heo, những lá nào đã ra?"*; Level 5: *"Ai đánh Q♥ và ngay trước hay sau ai trong vòng #4?"*) with countdown ring and crisp keyboard shortcuts (`1-9`, `Enter`).
2. **Post-Match Forensic Lab (Phân Tích Trí Nhớ & Nước Đi)**
   - Triggered immediately at round end (or accessible for completed rounds):
   - **Memory Accuracy Breakdown:** Overall score, latency-weighted recall accuracy, decay curve (Early / Mid / Late trick retention), and exact Error Taxonomy bars (`MissedPig`, `SuitConfusion`, `OwnerAttributionError`, `OrderSequenceError`, `PhantomCardRecall`, `PassInferenceBlindness`).
   - **52-Card Interactive Forensic Matrix:** Replay trick-by-trick timeline; hover or step through any turn to compare *User's Recalled Mental State* vs *Actual Public History*, plus optional *AI Belief & Endgame Review* showing where the Master AI deduced a pass or found a forced line.
3. **Adaptive Drills & Benchmark Readiness (Luyện Điểm Yếu & Hồ Sơ)**
   -Displays user's rolling weakness profile across Levels 1–5 and automatically launches **Targeted Adaptive Drills** generated deterministically by `tienlen-memory` (e.g., "High-2 Pressure Drill", "Suit-Confusion K/Q/J Drill", "Full 52-Card Reconstruction") — **with all 3 AI opponents locked at 100% Master strength**.
   - Rule Preset selector (`TLMN Đếm Lá` default, `TLMN Nhất-Nhì-Ba-Bét`, configurable rule toggles matching `RuleConfig`) + Bot Thinking Budget selector (`Fast 150ms`, `Master 450ms`, `Deep 1000ms`, running asynchronously in Web Worker so UI stays 60fps).

---

## 3. Web Worker & WASM Runtime Architecture

- **Main Thread (React 19 + TypeScript + Vite):** Pure UI state, keyboard shortcuts (`Space` = Đánh, `P` = Bỏ lượt, `Esc` = Bỏ chọn, `S` = Xếp bài), `<dialog>` memory probes, local IndexedDB persistence of user weakness profiles & match logs.
- **Dedicated AI Web Worker (`ai.worker.ts`):** Loads `tienlen_wasm.wasm` once at startup. Receives **strictly serialized `AiView` JSON/binary struct** (never full `GameState`!) and returns `{ action, searchStats: { iterations, determinizations, solverUsed, rootTopMoves } }`.
- **Zero-Cheat Separation in Browser Too:** The authoritative `GameSession` either lives inside a separate `engine.worker.ts` (or isolated TS/WASM engine store) that projects ONLY `AiView(seat)` when dispatching to `ai.worker.ts`, guaranteeing zero hidden-card leakage even in the browser runtime.
