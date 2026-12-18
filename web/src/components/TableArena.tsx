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
  settingsOpen?: boolean;
  tableWasmStatus: WasmRuntimeStatus;
  aiWasmStatus: WasmRuntimeStatus;
  wasmError: string | null;
  lastError: string | null;
  lastProbeAck: {
    probeId: number;
    latencyMs: number;
  } | null;
  mobileHandLayout?: MobileHandLayout;
  trainingAidDimIllegal?: boolean;
  onChangeMobileHandLayout?: (layout: MobileHandLayout) => void;
  onToggleCombatMode?: (combat: boolean) => void;
  onStartRound: () => void;
  onSubmitAction: (action: Action) => void;
  onPreviewSampleProbe?: () => void;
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
      return hideDetailedHistory ? 'Chờ vòng' : 'Đang chờ';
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

export const TableArena: React.FC<TableArenaProps> = ({
  isActiveTab,
  snapshot,
  assistanceMode,
  hudContract,
  probeActive,
  settingsOpen = false,
  tableWasmStatus,
  aiWasmStatus,
  wasmError,
  lastError,
  lastProbeAck,
  mobileHandLayout = 'fan',
  trainingAidDimIllegal = false,
  onStartRound,
  onSubmitAction,
}) => {
  const [selectedIds, setSelectedIds] = useState<CardId[]>([]);
  const [sortMode, setSortMode] = useState<SortMode>('rank');
  const [previewHandActive, setPreviewHandActive] = useState(false);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [visibleProbeAckId, setVisibleProbeAckId] = useState<number | null>(
    null,
  );

  const publicZoneRef = useRef<HTMLDivElement | null>(null);
  const humanZoneRef = useRef<HTMLDivElement | null>(null);
  const handContainerRef = useRef<HTMLDivElement | null>(null);
  const selectedIdsRef = useRef<CardId[]>([]);
  selectedIdsRef.current = selectedIds;

  // Auto-fade transient probe acknowledgment after 2.2s so the table remains serene
  useEffect(() => {
    if (!lastProbeAck) {
      setVisibleProbeAckId(null);
      return;
    }
    setVisibleProbeAckId(lastProbeAck.probeId);
    const timer = window.setTimeout(() => {
      setVisibleProbeAckId((curr) =>
        curr === lastProbeAck.probeId ? null : curr,
      );
    }, 2200);
    return () => window.clearTimeout(timer);
  }, [lastProbeAck]);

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

  useEffect(() => {
    const validSet = new Set(activeHandCards);
    setSelectedIds((prev) => prev.filter((id) => validSet.has(id)));
  }, [activeHandCards]);

  // Enforce native DOM inert on veiled zones while Memory Probe is open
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

  // Arena keyboard shortcuts (disabled when Settings or Probe is open)
  useEffect(() => {
    if (!isActiveTab || probeActive || settingsOpen) return;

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
    settingsOpen,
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
    const statusText = snapshot
      ? !hudContract.showPassOrBombBadges && isCombatMode
        ? isTurn
          ? 'Đang nghĩ…'
          : lastActionSummary(seat, events, true)
        : lastActionSummary(seat, events, isCombatMode)
      : 'Sẵn sàng';

    return (
      <section
        className={`opponent-seat ${areaClass} ${
          isTurn ? 'opponent-seat--active' : ''
        } ${probeActive ? 'arena-table-stage--veiled' : ''}`}
        aria-label={meta.name}
        data-seat={seat}
      >
        <div className="opponent-seat__head">
          {isTurn ? <span className="seat-turn-dot" aria-hidden="true" /> : null}
          <span className="seat-name">{meta.name}</span>
        </div>

        <OpponentCardStack
          cardCount={count}
          displayMode={hudContract.opponentDisplay}
          showNumericCount={!isCombatMode && hudContract.showHudCardCounters}
          seatName={meta.name}
        />

        <span className="seat-status">{statusText}</span>
      </section>
    );
  };

  const handSteps = Math.max(1, activeHandCards.length - 1);
  const midIdx = (activeHandCards.length - 1) / 2;
  const maxHalf = Math.max(1, midIdx);
  const handStyle = {
    '--hand-steps': handSteps,
    '--hand-count': activeHandCards.length,
  } as React.CSSProperties;

  return (
    <div className="arena-root">
      {lastError ? (
        <div className="floating-status floating-status--error" role="alert">
          {lastError}
        </div>
      ) : null}

      {lastProbeAck && visibleProbeAckId === lastProbeAck.probeId ? (
        <div className="floating-status" role="status">
          Đã ghi nhận trí nhớ
        </div>
      ) : null}

      {/* Seamless Radial Felt Tabletop — Zero Inner Boxes or Toolbars */}
      <div className="arena-table-stage" data-combat-mode={isCombatMode}>
        <div
          ref={publicZoneRef}
          aria-hidden={probeActive}
          style={{ display: 'contents' }}
        >
          {renderSeat(2, 'opponent-seat--top')}
          {renderSeat(1, 'opponent-seat--left')}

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
                <div className="center-trick__caption">
                  <span>
                    {TABLE_SEATS[snapshot.public.currentTrick.lastPlayer].name} ·{' '}
                    {formatComboKindVi(snapshot.public.currentTrick.combo.kind)}
                  </span>
                  {snapshot.public.currentTrick.pendingCut ? (
                    <span className="center-trick__cut">
                      Chặt chồng +{snapshot.public.currentTrick.pendingCut.accumulatedPenalty}
                    </span>
                  ) : null}
                </div>
              </>
            ) : snapshot ? (
              <div className="center-trick__empty">Vòng mới — Đánh tự do</div>
            ) : (
              <div className="center-trick__start">
                {wasmReady ? (
                  <button
                    type="button"
                    className="btn btn--primary btn--start"
                    onClick={onStartRound}
                  >
                    Chia bài ván mới
                  </button>
                ) : (
                  <>
                    <span className="center-trick__empty">
                      {wasmError ?? 'Đang chuẩn bị bàn đấu…'}
                    </span>
                    <button
                      type="button"
                      className="btn-link"
                      onClick={() => setPreviewHandActive((v) => !v)}
                    >
                      {previewHandActive ? 'Ẩn bài thử' : 'Xem thử tay bài'}
                    </button>
                  </>
                )}
              </div>
            )}
          </div>

          {renderSeat(3, 'opponent-seat--right')}
        </div>

        {/* Human Hand (Curved Natural Fan + Swipe Multi-Select) & Dual Primary Actions */}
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
              <span className="center-trick__empty" aria-hidden="true">
                ·
              </span>
            ) : (
              activeHandCards.map((cid, idx) => {
                const isSelected = selectedIds.includes(cid);
                const allowDim =
                  !isCombatMode &&
                  trainingAidDimIllegal &&
                  isHumanTurn &&
                  legalSingleCardIds.size > 0 &&
                  !legalSingleCardIds.has(cid);
                const delta = idx - midIdx;
                const norm =
                  activeHandCards.length <= 1 ? 0 : delta / maxHalf;
                const slotStyle =
                  mobileHandLayout === 'rows'
                    ? undefined
                    : ({
                        '--fan-deg': `${(delta * 1.25).toFixed(2)}deg`,
                        '--fan-y': `${(norm * norm * 9).toFixed(1)}px`,
                      } as React.CSSProperties);
                return (
                  <div
                    key={cid}
                    className="human-hand__slot"
                    style={slotStyle}
                  >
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
            <div className="human-controls__meta">
              <button
                type="button"
                className="btn-link"
                onClick={handleCycleSort}
              >
                Xếp bài ({sortMode === 'rank' ? 'Giá trị' : 'Chất'})
                <span className="kbd-hint">S</span>
              </button>

              {selectedIds.length > 0 ? (
                <>
                  <span className="meta-dot" aria-hidden="true">·</span>
                  <span className="selection-readout">
                    {selectedIds.length} lá
                    {selectedCombo
                      ? ` · ${formatComboKindVi(selectedCombo.kind)}`
                      : ''}
                  </span>
                  <span className="meta-dot" aria-hidden="true">·</span>
                  <button
                    type="button"
                    className="btn-link"
                    onClick={handleClearSelection}
                  >
                    Bỏ chọn
                  </button>
                </>
              ) : null}

              {statusMessage ? (
                <span className="selection-feedback" role="status">
                  {statusMessage}
                </span>
              ) : null}
            </div>

            <div className="human-controls__actions">
              {isCutWindow ? (
                <button
                  type="button"
                  className="btn btn--secondary-danger"
                  onClick={() => onSubmitAction({ type: 'DeclineCutWindow' })}
                >
                  Không chặt
                </button>
              ) : (
                <button
                  type="button"
                  className="btn btn--secondary"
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
