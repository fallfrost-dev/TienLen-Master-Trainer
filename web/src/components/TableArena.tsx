import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Action,
  AssistanceMode,
  CardId,
  CombatHudContract,
  Combo,
  HumanTableSnapshot,
  MemoryLevel,
  PlayerId,
  PublicEvent,
  TABLE_SEATS,
} from '../types/protocol.ts';
import {
  classifySelectedCards,
  formatCardLabel,
  formatComboKindVi,
  maskToCards,
  sortCardsAscending,
  sortCardsBySuitThenRank,
} from '../utils/cards.ts';
import { SAMPLE_HUMAN_HAND_CARDS } from '../utils/sampleData.ts';
import { MobileHandLayout } from '../utils/storage.ts';
import { WasmRuntimeStatus } from '../workers/useEngineBridge.ts';
import { OpponentCardStack, PlayingCard } from './PlayingCard.tsx';

export interface TableArenaProps {
  isActiveTab: boolean;
  snapshot: HumanTableSnapshot | null;
  memoryLevel: MemoryLevel;
  assistanceMode: AssistanceMode;
  hudContract: CombatHudContract;
  probeActive: boolean;
  tableWasmStatus: WasmRuntimeStatus;
  aiWasmStatus: WasmRuntimeStatus;
  wasmError: string | null;
  lastError: string | null;
  lastProbeAck: {
    probeId: number;
    latencyMs: number;
  } | null;
  mobileHandLayout?: MobileHandLayout;
  onChangeMobileHandLayout?: (layout: MobileHandLayout) => void;
  onToggleCombatMode: (combat: boolean) => void;
  onStartRound: () => void;
  onSubmitAction: (action: Action) => void;
  onPreviewSampleProbe: () => void;
}

type SortMode = 'rank' | 'suit';

function lastActionSummary(
  seat: PlayerId,
  events: readonly PublicEvent[],
  hideDetailedHistory: boolean,
): string {
  for (let i = events.length - 1; i >= 0; i--) {
    const ev = events[i];
    if (!ev) continue;
    if (ev.type === 'TrickWon') {
      return hideDetailedHistory ? '—' : 'Đang chờ';
    }
    if (ev.type === 'Passed' && ev.player === seat) {
      return 'Bỏ lượt';
    }
    if (ev.type === 'ComboPlayed' && ev.player === seat) {
      return `${formatComboKindVi(ev.combo.kind)}${ev.isCut ? ' · Chặt' : ''}`;
    }
  }
  return 'Sẵn sàng';
}

function computeMobileFanOverlap(cardCount: number): string {
  if (cardCount <= 6) return '4px';
  if (cardCount <= 8) return '-8px';
  if (cardCount <= 10) return '-14px';
  return 'clamp(-24px, calc((100vw - 44px - 46px) / 12 - 46px), -8px)';
}

export const TableArena: React.FC<TableArenaProps> = ({
  isActiveTab,
  snapshot,
  memoryLevel,
  assistanceMode,
  hudContract,
  probeActive,
  tableWasmStatus,
  aiWasmStatus,
  wasmError,
  lastError,
  lastProbeAck,
  mobileHandLayout = 'fan',
  onChangeMobileHandLayout,
  onToggleCombatMode,
  onStartRound,
  onSubmitAction,
  onPreviewSampleProbe,
}) => {
  const [selectedIds, setSelectedIds] = useState<CardId[]>([]);
  const [sortMode, setSortMode] = useState<SortMode>('rank');
  const [previewHandActive, setPreviewHandActive] = useState(false);
  const [trainingAidDimIllegal, setTrainingAidDimIllegal] = useState(false);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);

  const publicZoneRef = useRef<HTMLDivElement | null>(null);
  const humanZoneRef = useRef<HTMLDivElement | null>(null);
  const handContainerRef = useRef<HTMLDivElement | null>(null);
  const selectedIdsRef = useRef<CardId[]>([]);
  selectedIdsRef.current = selectedIds;

  // Touch / pointer swipe multi-select state
  const swipeGestureRef = useRef<{
    active: boolean;
    dragged: boolean;
    startX: number;
    startY: number;
    startId: CardId;
    lastIdx: number;
    targetSelected: boolean;
    visited: Set<CardId>;
  } | null>(null);
  const lastDragFinishedAtRef = useRef<number>(0);

  useEffect(() => {
    const endSwipeIfActive = () => {
      const g = swipeGestureRef.current;
      if (!g) return;
      if (g.dragged) {
        lastDragFinishedAtRef.current = performance.now();
      }
      swipeGestureRef.current = null;
    };
    window.addEventListener('pointerup', endSwipeIfActive);
    window.addEventListener('pointercancel', endSwipeIfActive);
    return () => {
      window.removeEventListener('pointerup', endSwipeIfActive);
      window.removeEventListener('pointercancel', endSwipeIfActive);
    };
  }, []);

  const isCombatMode =
    assistanceMode === 'CombatStandard' || assistanceMode === 'CombatProBlind';

  const wasmReady =
    tableWasmStatus === 'ready' && aiWasmStatus === 'ready';

  const activeHandCards = useMemo(() => {
    const raw = snapshot
      ? maskToCards(snapshot.myHand)
      : previewHandActive
        ? SAMPLE_HUMAN_HAND_CARDS
        : [];
    return sortMode === 'rank'
      ? sortCardsAscending(raw)
      : sortCardsBySuitThenRank(raw);
  }, [snapshot, previewHandActive, sortMode]);

  // Clear stale selected cards if hand changes
  useEffect(() => {
    const validSet = new Set(activeHandCards);
    setSelectedIds((prev) => prev.filter((id) => validSet.has(id)));
  }, [activeHandCards]);

  // Apply native DOM inert to veiled zones behind ProbeCurtain
  useEffect(() => {
    if (publicZoneRef.current) {
      publicZoneRef.current.inert = probeActive;
    }
    if (humanZoneRef.current) {
      humanZoneRef.current.inert =
        probeActive && hudContract.strictBlindProbeHand;
    }
  }, [probeActive, hudContract.strictBlindProbeHand]);

  const selectedCombo: Combo | null = useMemo(
    () => classifySelectedCards(selectedIds),
    [selectedIds],
  );

  const legalPlayMasks = useMemo(() => {
    const masks = new Set<number>();
    if (!snapshot) return masks;
    for (const action of snapshot.legalActions) {
      if (action.type === 'Play') {
        masks.add(action.combo.mask);
      }
    }
    return masks;
  }, [snapshot]);

  const legalSingleCardIds = useMemo(() => {
    const ids = new Set<CardId>();
    if (!snapshot) return ids;
    for (const action of snapshot.legalActions) {
      if (action.type === 'Play') {
        for (const c of maskToCards(action.combo.mask)) {
          ids.add(c);
        }
      }
    }
    return ids;
  }, [snapshot]);

  const isHumanTurn =
    !!snapshot &&
    snapshot.engineStatus === 'Active' &&
    snapshot.public.phase !== 'Terminal' &&
    snapshot.public.currentTurn === snapshot.humanSeat;

  const canPass =
    isHumanTurn &&
    snapshot.legalActions.some((a) => a.type === 'Pass');

  const isCutWindow =
    isHumanTurn &&
    snapshot.public.phase === 'CutWindow' &&
    snapshot.legalActions.some((a) => a.type === 'DeclineCutWindow');

  const applyCardSelectionState = useCallback(
    (cardId: CardId, shouldSelect: boolean) => {
      setSelectedIds((prev) => {
        const exists = prev.includes(cardId);
        if (shouldSelect && !exists) return [...prev, cardId];
        if (!shouldSelect && exists) return prev.filter((id) => id !== cardId);
        return prev;
      });
      setStatusMessage(null);
    },
    [],
  );

  const handleToggleCard = useCallback((cardId: CardId) => {
    // Suppress trailing synthetic click immediately following a swipe multi-select gesture
    if (performance.now() - lastDragFinishedAtRef.current < 150) {
      return;
    }
    setSelectedIds((prev) =>
      prev.includes(cardId)
        ? prev.filter((id) => id !== cardId)
        : [...prev, cardId],
    );
    setStatusMessage(null);
  }, []);

  const readCardIdFromTarget = (target: EventTarget | null): CardId | null => {
    if (!(target instanceof Element)) return null;
    const btn = target.closest<HTMLElement>('[data-card-id]');
    if (!btn) return null;
    const raw = btn.getAttribute('data-card-id');
    if (raw === null) return null;
    const num = Number(raw);
    return Number.isInteger(num) ? num : null;
  };

  const handleHandPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    const startId = readCardIdFromTarget(e.target);
    if (startId === null) return;
    const startIdx = activeHandCards.indexOf(startId);
    if (startIdx === -1) return;
    const currentlySelected = selectedIdsRef.current.includes(startId);
    swipeGestureRef.current = {
      active: true,
      dragged: false,
      startX: e.clientX,
      startY: e.clientY,
      startId,
      lastIdx: startIdx,
      targetSelected: !currentlySelected,
      visited: new Set([startId]),
    };
  };

  const handleHandPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const g = swipeGestureRef.current;
    if (!g || !g.active) return;

    const hitEl =
      typeof document.elementFromPoint === 'function'
        ? document.elementFromPoint(e.clientX, e.clientY)
        : null;
    const hitId = readCardIdFromTarget(hitEl);
    const dist = Math.hypot(e.clientX - g.startX, e.clientY - g.startY);

    if (!g.dragged && (dist > 10 || (hitId !== null && hitId !== g.startId))) {
      g.dragged = true;
      applyCardSelectionState(g.startId, g.targetSelected);
    }

    if (g.dragged && hitId !== null) {
      const hitIdx = activeHandCards.indexOf(hitId);
      if (hitIdx !== -1) {
        const lo = Math.min(g.lastIdx, hitIdx);
        const hi = Math.max(g.lastIdx, hitIdx);
        for (let idx = lo; idx <= hi; idx++) {
          const cid = activeHandCards[idx];
          if (cid !== undefined && !g.visited.has(cid)) {
            g.visited.add(cid);
            applyCardSelectionState(cid, g.targetSelected);
          }
        }
        g.lastIdx = hitIdx;
      } else if (!g.visited.has(hitId)) {
        g.visited.add(hitId);
        applyCardSelectionState(hitId, g.targetSelected);
      }
    }
  };

  const handleHandPointerEnd = () => {
    const g = swipeGestureRef.current;
    if (g && g.dragged) {
      lastDragFinishedAtRef.current = performance.now();
    }
    swipeGestureRef.current = null;
  };

  const handleNavigateCard = useCallback(
    (cardId: CardId, direction: -1 | 1) => {
      const idx = activeHandCards.indexOf(cardId);
      if (idx === -1) return;
      const nextIdx = Math.max(
        0,
        Math.min(activeHandCards.length - 1, idx + direction),
      );
      const nextId = activeHandCards[nextIdx];
      if (nextId === undefined) return;
      const el = handContainerRef.current?.querySelector<HTMLButtonElement>(
        `button[data-card-id="${nextId}"]`,
      );
      el?.focus();
    },
    [activeHandCards],
  );

  const handlePlaySelected = useCallback(() => {
    if (!selectedCombo) {
      setStatusMessage('Tổ hợp bài đang chọn không hợp lệ.');
      return;
    }
    if (!snapshot) {
      setStatusMessage(
        `Đã chọn ${formatComboKindVi(selectedCombo.kind)} (${selectedIds.map(formatCardLabel).join(' ')}) — Chế độ UI Preview chưa nối WASM.`,
      );
      return;
    }
    if (!isHumanTurn) {
      setStatusMessage('Chưa tới lượt của bạn.');
      return;
    }
    if (!legalPlayMasks.has(selectedCombo.mask)) {
      setStatusMessage('Bộ bài chọn không chặt được bài trên bàn.');
      return;
    }
    onSubmitAction({ type: 'Play', combo: selectedCombo });
    setSelectedIds([]);
    setStatusMessage(null);
  }, [selectedCombo, selectedIds, snapshot, isHumanTurn, legalPlayMasks, onSubmitAction]);

  const handlePass = useCallback(() => {
    if (!canPass) return;
    onSubmitAction({ type: 'Pass' });
    setSelectedIds([]);
    setStatusMessage(null);
  }, [canPass, onSubmitAction]);

  const handleClearSelection = useCallback(() => {
    setSelectedIds([]);
    setStatusMessage(null);
  }, []);

  const handleCycleSort = useCallback(() => {
    setSortMode((prev) => (prev === 'rank' ? 'suit' : 'rank'));
  }, []);

  // Global Arena keyboard shortcuts: Space=Đánh, P=Bỏ lượt, Esc=Bỏ chọn, S=Xếp bài
  useEffect(() => {
    if (!isActiveTab || probeActive) return;

    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target;
      if (
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target instanceof HTMLSelectElement
      ) {
        return;
      }

      if (e.code === 'Space') {
        if (target instanceof HTMLButtonElement && !target.dataset.cardId) {
          return;
        }
        e.preventDefault();
        handlePlaySelected();
      } else if (e.key === 'p' || e.key === 'P') {
        e.preventDefault();
        handlePass();
      } else if (e.key === 'Escape') {
        e.preventDefault();
        handleClearSelection();
      } else if (e.key === 's' || e.key === 'S') {
        e.preventDefault();
        handleCycleSort();
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    isActiveTab,
    probeActive,
    handlePlaySelected,
    handlePass,
    handleClearSelection,
    handleCycleSort,
  ]);

  const events = snapshot?.public.eventHistory ?? [];
  const trickCards = snapshot?.public.currentTrick
    ? maskToCards(snapshot.public.currentTrick.combo.mask)
    : [];

  const renderSeat = (seat: PlayerId, areaClass: string) => {
    const meta = TABLE_SEATS[seat];
    const isTurn =
      !!snapshot &&
      snapshot.public.phase !== 'Terminal' &&
      snapshot.public.currentTurn === seat;
    const count = snapshot ? (snapshot.public.handCounts[seat] ?? 0) : 13;
    const actionText = snapshot
      ? lastActionSummary(seat, events, isCombatMode)
      : 'Chờ WASM';

    return (
      <section
        className={`seat-card ${areaClass} ${isTurn ? 'seat-card--active' : ''} ${
          probeActive ? 'arena-table-stage--veiled' : ''
        }`}
        aria-label={`${meta.name} (${meta.roleLabel})`}
        data-seat={seat}
      >
        <div className="seat-header">
          <span className="seat-name">{meta.name}</span>
          <span className={`pill ${isTurn ? 'pill--gold' : ''}`}>
            {meta.archetype === 'TempoAssassin'
              ? 'Tempo'
              : meta.archetype === 'ControlTrap'
                ? 'Control'
                : 'Predator'}
          </span>
        </div>

        <OpponentCardStack
          cardCount={count}
          displayMode={hudContract.opponentDisplay}
          showNumericCount={!isCombatMode && hudContract.showHudCardCounters}
          seatName={meta.name}
        />

        {!hudContract.showPassOrBombBadges && isCombatMode ? (
          <span className="seat-last-action">
            {isTurn ? 'Đang tính nước…' : actionText}
          </span>
        ) : (
          <span className="seat-last-action">{actionText}</span>
        )}
      </section>
    );
  };

  const handStyle = {
    '--mobile-fan-overlap': computeMobileFanOverlap(activeHandCards.length),
  } as React.CSSProperties;

  return (
    <div className="arena-root">
      {/* Arena Toolbar */}
      <div className="arena-toolbar">
        <div className="arena-toolbar__group">
          <button
            type="button"
            className="btn btn--primary btn--sm"
            onClick={onStartRound}
            disabled={!wasmReady}
          >
            Ván mới (Master AI)
          </button>

          <button
            type="button"
            className={`btn btn--sm ${isCombatMode ? 'btn--primary' : ''}`}
            aria-pressed={isCombatMode}
            onClick={() => onToggleCombatMode(!isCombatMode)}
          >
            {isCombatMode
              ? 'Thực chiến không trợ giúp: BẬT'
              : 'Thực chiến không trợ giúp: TẮT'}
          </button>

          {!isCombatMode ? (
            <label className="pill" style={{ cursor: 'pointer' }}>
              <input
                type="checkbox"
                checked={trainingAidDimIllegal}
                onChange={(e) => setTrainingAidDimIllegal(e.target.checked)}
              />
              Làm mờ lá không chặn được (Drill)
            </label>
          ) : null}
        </div>

        <div className="arena-toolbar__group">
          <span className="pill pill--gold">Level {memoryLevel}</span>
          <span className="pill">
            {assistanceMode === 'CombatProBlind'
              ? 'Pro Blind'
              : assistanceMode === 'CombatStandard'
                ? 'Combat Standard'
                : 'Drill Focused'}
          </span>
          {onChangeMobileHandLayout ? (
            <button
              type="button"
              className="btn btn--ghost btn--sm mobile-hand-toggle"
              onClick={() =>
                onChangeMobileHandLayout(
                  mobileHandLayout === 'fan' ? 'rows' : 'fan',
                )
              }
              aria-label="Chuyển bố cục tay bài trên điện thoại"
            >
              {mobileHandLayout === 'fan' ? 'Tay bài: 1 hàng' : 'Tay bài: 2 hàng'}
            </button>
          ) : null}
          <button
            type="button"
            className="btn btn--ghost btn--sm"
            onClick={onPreviewSampleProbe}
          >
            Thử Probe Modal
          </button>
        </div>
      </div>

      {/* Honest WASM Standby Banner — Never Fake Master AI in JS */}
      {!wasmReady ? (
        <div className="wasm-banner" role="status">
          <div>
            <strong>WASM Engine Standby (M5b Pending):</strong>{' '}
            <span>
              {wasmError ??
                'Đang chờ tệp wasm/tienlen_wasm.wasm. Không giả lập AI bằng TypeScript.'}
            </span>
          </div>
          {!snapshot ? (
            <button
              type="button"
              className="btn btn--sm"
              onClick={() => setPreviewHandActive((v) => !v)}
            >
              {previewHandActive ? 'Ẩn bài thử UI' : 'Xem thử tay bài (UI Preview)'}
            </button>
          ) : null}
        </div>
      ) : null}

      {lastError ? (
        <div className="toast-status pill--crimson" role="alert">
          {lastError}
        </div>
      ) : null}

      {lastProbeAck ? (
        <div className="toast-status" role="status">
          <span className="mono">
            Đã ghi nhận ({lastProbeAck.latencyMs} ms)
          </span>
          {assistanceMode === 'CombatStandard' ||
          assistanceMode === 'CombatProBlind'
            ? ' — Kết quả chi tiết được niêm phong tới cuối ván.'
            : null}
        </div>
      ) : null}

      {/* Tactical 4-Seat Table (75%+ viewport, adapts to Portrait/Landscape) */}
      <div className="arena-table-stage" data-combat-mode={isCombatMode}>
        <div
          ref={publicZoneRef}
          aria-hidden={probeActive}
          className={probeActive ? 'arena-table-stage--veiled' : ''}
          style={{ display: 'contents' }}
        >
          {renderSeat(2, 'seat-card--top')}
          {renderSeat(1, 'seat-card--left')}

          <div
            className={`center-trick ${probeActive ? 'arena-table-stage--veiled' : ''}`}
            aria-label="Khu vực bài trên bàn"
            data-testid="center-trick"
          >
            {snapshot?.public.currentTrick ? (
              <>
                <div className="center-trick__cards">
                  {trickCards.map((cid) => (
                    <PlayingCard key={cid} cardId={cid} compact />
                  ))}
                </div>
                <div className="arena-toolbar__group">
                  <span className="pill">
                    {TABLE_SEATS[snapshot.public.currentTrick.lastPlayer].name} đánh{' '}
                    {formatComboKindVi(snapshot.public.currentTrick.combo.kind)}
                  </span>
                  {snapshot.public.currentTrick.pendingCut ? (
                    <span className="pill pill--crimson mono">
                      Chặt chồng +{snapshot.public.currentTrick.pendingCut.accumulatedPenalty}
                    </span>
                  ) : null}
                </div>
              </>
            ) : (
              <div className="center-trick__empty">
                {snapshot ? 'Vòng mới — Đánh tự do' : 'Bàn đấu sẵn sàng'}
              </div>
            )}
          </div>

          {renderSeat(3, 'seat-card--right')}
        </div>

        {/* Bottom Seat: Human 13-Card Hand + Touch Swipe Multi-Select + Action Bar */}
        <section
          ref={humanZoneRef}
          aria-hidden={probeActive && hudContract.strictBlindProbeHand}
          className={`human-zone ${isHumanTurn ? 'human-zone--active' : ''} ${
            probeActive && hudContract.strictBlindProbeHand
              ? 'arena-table-stage--veiled'
              : ''
          }`}
          aria-label="Bài của bạn"
        >
          <div
            ref={handContainerRef}
            className={`human-hand ${
              mobileHandLayout === 'rows'
                ? 'human-hand--rows'
                : 'human-hand--fan'
            }`}
            style={handStyle}
            role="group"
            aria-label="Tay bài 13 lá (chạm hoặc vuốt ngang để chọn nhiều lá)"
            onPointerDown={handleHandPointerDown}
            onPointerMove={handleHandPointerMove}
            onPointerUp={handleHandPointerEnd}
            onPointerCancel={handleHandPointerEnd}
          >
            {activeHandCards.length === 0 ? (
              <span className="center-trick__empty">
                Chưa có ván đấu đang chạy
              </span>
            ) : (
              activeHandCards.map((cid) => {
                const isSelected = selectedIds.includes(cid);
                const allowDim =
                  !isCombatMode &&
                  trainingAidDimIllegal &&
                  isHumanTurn &&
                  legalSingleCardIds.size > 0 &&
                  !legalSingleCardIds.has(cid);
                return (
                  <div key={cid} className="human-hand__slot">
                    <PlayingCard
                      cardId={cid}
                      interactive
                      selected={isSelected}
                      dimmed={allowDim}
                      onToggle={handleToggleCard}
                      onKeyNavigate={handleNavigateCard}
                    />
                  </div>
                );
              })
            )}
          </div>

          <div className="human-controls">
            <div className="arena-toolbar__group">
              <span className="pill mono">
                Đang chọn: {selectedIds.length} lá
                {selectedCombo ? ` · ${formatComboKindVi(selectedCombo.kind)}` : ''}
              </span>
              {statusMessage ? (
                <span className="toast-status" role="status">
                  {statusMessage}
                </span>
              ) : null}
            </div>

            <div className="human-controls__actions">
              <button
                type="button"
                className="btn btn--ghost btn--sm"
                onClick={handleCycleSort}
              >
                Xếp bài ({sortMode === 'rank' ? 'Giá trị' : 'Chất'})
                <span className="kbd-hint">S</span>
              </button>

              <button
                type="button"
                className="btn btn--ghost btn--sm"
                onClick={handleClearSelection}
                disabled={selectedIds.length === 0}
              >
                Bỏ chọn <span className="kbd-hint">Esc</span>
              </button>

              {isCutWindow ? (
                <button
                  type="button"
                  className="btn btn--danger btn--sm"
                  onClick={() => onSubmitAction({ type: 'DeclineCutWindow' })}
                >
                  Không chặt
                </button>
              ) : (
                <button
                  type="button"
                  className="btn btn--sm"
                  onClick={handlePass}
                  disabled={!canPass}
                >
                  Bỏ lượt <span className="kbd-hint">P</span>
                </button>
              )}

              <button
                type="button"
                className="btn btn--primary"
                onClick={handlePlaySelected}
                disabled={
                  selectedIds.length === 0 || (!!snapshot && !isHumanTurn)
                }
              >
                Đánh bài <span className="kbd-hint">Space</span>
              </button>
            </div>
          </div>
        </section>
      </div>

      {/* Explicit Guardrail: Never render live counters/logs in Combat modes */}
      {isCombatMode ? (
        <span className="sr-only" data-testid="combat-hud-enforced">
          No-Assistance Combat Mode Active
        </span>
      ) : null}
    </div>
  );
};
