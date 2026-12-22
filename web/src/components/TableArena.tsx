import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Action,
  AssistanceMode,
  CardId,
  CombatHudContract,
  HumanTableSnapshot,
  GameMode,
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
  maskFromCards,
  sortCardsAscending,
  sortCardsBySuitThenRank,
} from '../utils/cards.ts';
import { finishOrder, places } from '../utils/placements.ts';
import { smartChoices } from '../utils/smartSelect.ts';
import { SAMPLE_HUMAN_HAND_CARDS } from '../utils/sampleData.ts';
import { MobileHandLayout } from '../utils/storage.ts';
import { TurnEvent, WasmRuntimeStatus } from '../workers/useEngineBridge.ts';
import { OpponentCardStack, PlayingCard } from './PlayingCard.tsx';

import { BotPortrait } from './BotPortrait.tsx';
import { TableMotion, useTableMotion } from './useTableMotion.ts';

export interface TableArenaProps extends TableMotion {
  isActiveTab: boolean;
  snapshot: HumanTableSnapshot | null;
  memoryLevel: MemoryLevel;
  assistanceMode: AssistanceMode;
  hudContract: CombatHudContract;
  probeActive: boolean;
  smartSelect?: boolean;
  playback?: TurnEvent | null;
  inputLocked?: boolean;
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
  gameMode?: GameMode;
  onChangeGameMode?: (mode: GameMode) => void;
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
  memoryLevel,
  motion, phase, visible, finishMotion, cue,
  snapshot,
  assistanceMode,
  hudContract,
  probeActive,
  smartSelect = true,
  playback,
  inputLocked = false,
  settingsOpen = false,
  tableWasmStatus,
  aiWasmStatus,
  wasmError,
  lastError,
  lastProbeAck,
  mobileHandLayout = 'fan',
  trainingAidDimIllegal = false,
  gameMode, onChangeGameMode, onStartRound,
  onSubmitAction,
}) => {
  type Selection = { ids: CardId[]; anchor?: CardId };
  const [history, setHistory] = useState<Selection[]>([]);
  const current = history[history.length - 1];
  const selectedIds = current?.ids ?? [];
  const remember = useCallback((next: Selection) => {
    cue?.('pick');
    setHistory(prev => [...prev.slice(-49), next]);
    setStatusMessage(null);
  }, [cue]);
  const [sortMode, setSortMode] = useState<SortMode>('rank');
  const [previewHandActive, setPreviewHandActive] = useState(false);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [visibleProbeAckId, setVisibleProbeAckId] = useState<number | null>(
    null,
  );

  const publicZoneRef = useRef<HTMLDivElement | null>(null);
  const humanZoneRef = useRef<HTMLDivElement | null>(null);
  const handContainerRef = useRef<HTMLDivElement | null>(null);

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
    pointerId: number;
    before: CardId[];
    dragged: boolean;
    startX: number;
    startY: number;
    startId: CardId;
    lastIdx: number;
    targetSelected: boolean;
    visited: Set<CardId>;
  } | null>(null);
  const lastDragFinishedAtRef = useRef<number>(-Infinity);

  useEffect(() => {
    const endSwipeIfActive = (event: PointerEvent) => {
      const g = swipeGestureRef.current;
      if (!g || g.pointerId !== event.pointerId) return;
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
    setHistory([]);
    setStatusMessage(null);
    swipeGestureRef.current = null;
  }, [snapshot?.myHand, snapshot?.public.currentTurn, smartSelect]);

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

  const selectedMask = maskFromCards(selectedIds);
  const selectedAction = snapshot?.legalActions.find(
    action => action.type === 'Play' && action.combo.mask === selectedMask,
  );
  const selectedCombo = selectedAction?.type === 'Play' ? selectedAction.combo
    : snapshot ? null : classifySelectedCards(selectedIds);
  const choices = useMemo(() =>
    snapshot && smartSelect && current?.anchor !== undefined
      ? smartChoices(snapshot.legalActions, current.anchor, !!snapshot.public.currentTrick)
      : [], [snapshot, smartSelect, current?.anchor]);
  const choiceIndex = choices.findIndex(c => c.combo.mask === selectedMask);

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

  const blocked = inputLocked || !isActiveTab || settingsOpen || probeActive;
  const isHumanTurn =
    !blocked &&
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

  const canSelect = isHumanTurn || (!blocked && !snapshot && previewHandActive);

  useEffect(() => {
    if (!canSelect) swipeGestureRef.current = null;
  }, [canSelect]);

  const handleToggleCard = (cardId: CardId) => {
    if (!canSelect || performance.now() - lastDragFinishedAtRef.current < 150) return;
    if (smartSelect && snapshot && !selectedIds.length) {
      const first = smartChoices(snapshot.legalActions, cardId, !!snapshot.public.currentTrick)[0];
      if (first) {
        remember({ ids: first.cards, anchor: cardId });
        return;
      }
    }
    remember({ ids: selectedIds.includes(cardId)
      ? selectedIds.filter(id => id !== cardId) : [...selectedIds, cardId] });
  };

  const readCardIdFromTarget = (target: EventTarget | null): CardId | null => {
    if (!(target instanceof Element)) return null;
    const btn = target.closest<HTMLElement>('[data-card-id]');
    if (!btn || !handContainerRef.current?.contains(btn)) return null;
    const raw = btn.getAttribute('data-card-id');
    if (raw === null) return null;
    const num = Number(raw);
    return Number.isInteger(num) ? num : null;
  };

  const handleHandPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!canSelect || swipeGestureRef.current) return;
    lastDragFinishedAtRef.current = -Infinity;
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    const startId = readCardIdFromTarget(e.target);
    if (startId === null) return;
    const startIdx = activeHandCards.indexOf(startId);
    if (startIdx === -1) return;
    const currentlySelected = selectedIds.includes(startId);
    swipeGestureRef.current = {
      pointerId: e.pointerId,
      before: selectedIds,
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
    if (!canSelect || !g || g.pointerId !== e.pointerId) return;

    const hitEl =
      typeof document.elementFromPoint === 'function'
        ? document.elementFromPoint(e.clientX, e.clientY)
        : null;
    const hitId = readCardIdFromTarget(hitEl);
    const dist = Math.hypot(e.clientX - g.startX, e.clientY - g.startY);

    if (!g.dragged && dist <= 10 && (hitId === null || hitId === g.startId)) return;
    const firstMove = !g.dragged;
    g.dragged = true;
    const previousSize = g.visited.size;
    if (hitId !== null) {
      const hitIdx = activeHandCards.indexOf(hitId);
      if (hitIdx >= 0) {
        for (let i = Math.min(g.lastIdx, hitIdx); i <= Math.max(g.lastIdx, hitIdx); i++) {
          g.visited.add(activeHandCards[i]!);
        }
        g.lastIdx = hitIdx;
      }
    }
    if (!firstMove && previousSize === g.visited.size) return;
    const ids = g.targetSelected
      ? [...new Set([...g.before, ...g.visited])]
      : g.before.filter(id => !g.visited.has(id));
    // Replace the in-progress swipe so one undo reverses the whole gesture.
    if (firstMove) remember({ ids });
    else setHistory(prev => [...prev.slice(0, -1), { ids }]);
  };

  const handleHandPointerEnd = (event: React.PointerEvent) => {
    if (swipeGestureRef.current?.pointerId !== event.pointerId) return;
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

  const { stage, captureHand } = useTableMotion(
    { motion, phase, visible, finishMotion, cue }, playback,
    activeHandCards.join(',') + mobileHandLayout,
  );
  const handlePlaySelected = useCallback(() => {
    if (!canSelect) return;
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
    if (selectedAction) {
      captureHand();
      onSubmitAction(selectedAction);
    }
    setHistory([]);
    setStatusMessage(null);
  }, [canSelect, selectedCombo, selectedIds, snapshot, selectedAction, onSubmitAction, captureHand]);

  const handlePass = useCallback(() => {
    if (!canPass) return;
    onSubmitAction({ type: 'Pass' });
    setHistory([]);
    setStatusMessage(null);
  }, [canPass, onSubmitAction]);

  const handleClearSelection = useCallback(() => {
    if (canSelect && selectedIds.length) remember({ ids: [] });
  }, [canSelect, selectedIds.length, remember]);

  const handleCycleSort = useCallback(() => {
    setSortMode((prev) => (prev === 'rank' ? 'suit' : 'rank'));
  }, []);

  // Arena keyboard shortcuts (disabled when Settings or Probe is open)
  useEffect(() => {
    if (!canSelect) return;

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
    canSelect,
    handlePlaySelected,
    handlePass,
    handleClearSelection,
    handleCycleSort,
  ]);

  const events = snapshot?.public.eventHistory ?? [];
  const trick = snapshot?.public.currentTrick;
  const ranked = snapshot?.public.config.gameMode === 'NhatNhiBaBet';
  const order = !ranked ? [] : !phase && snapshot?.public.phase === 'Terminal'
    ? finishOrder(events) : snapshot?.public.finishedOrder ?? [];
  const myPlace = probeActive ? undefined : places[order.indexOf(0)];
  // Only TrickWon closes the public prefix. Passes and cuts stay in the trick.
  const start = events.map(e => e.type).lastIndexOf('TrickWon') + 1;
  const plays = !phase && snapshot?.public.phase === 'Terminal' ? []
    : events.slice(start).filter(e => e.type === 'ComboPlayed');
  const latest = plays[plays.length - 1];
  const actor = playback?.player ?? latest?.player;
  const caption = playback?.type === 'Passed' ? 'Bỏ lượt'
    : latest ? formatComboKindVi(latest.combo.kind) + (latest.isCut ? ' · Chặt' : '') : '';
  const winner = phase === 'collect' ? latest?.player : undefined;
  const waiting = !snapshot && !previewHandActive && wasmReady;
  const renderSeat = (seat: PlayerId, areaClass: string) => {
    const meta = TABLE_SEATS[seat];
    const isTurn = playback ? playback.player === seat :
      !!snapshot &&
      snapshot.public.phase !== 'Terminal' &&
      snapshot.public.currentTurn === seat;
    const count = snapshot ? (snapshot.public.handCounts[seat] ?? 0) : 13;
    const place = probeActive ? undefined : places[order.indexOf(seat)];
    const statusText = playback?.player === seat ? caption : snapshot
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
        data-winner={winner === seat}
      >
        <BotPortrait seat={seat} />
        <div className="opponent-seat__head">
          <span className="seat-name">{meta.name}</span>
          {snapshot && !probeActive && hudContract.opponentDisplay !== 'BlankHiddenStack' &&
            <span className="seat-count" aria-label={`${count} lá`}>{count}</span>}
        </div>

        <OpponentCardStack
          cardCount={count}
          displayMode={hudContract.opponentDisplay}
          showNumericCount={false}
          seatName={meta.name}
        />

        <span className={place ? 'seat-status finish-place' : 'seat-status'}>{place ?? statusText}</span>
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
      <div ref={stage} className="arena-table-stage" data-combat-mode={isCombatMode}
        data-waiting={waiting} data-phase={phase} data-terminal={snapshot?.public.phase === 'Terminal'}>
        <div
          ref={publicZoneRef}
          aria-hidden={probeActive}
          style={{ display: 'contents' }}
        >
          {renderSeat(2, 'opponent-seat--top')}
          {renderSeat(1, 'opponent-seat--left')}

          <div
            className={`center-trick ${actor !== undefined ? 'center-trick--occupied' : ''} ${probeActive ? 'arena-table-stage--veiled' : ''}`}
            aria-label="Khu vực bài trên bàn"
            data-testid="center-trick"
            aria-live="polite"
            aria-atomic="true"
            data-actor={playback?.player}
            data-action={playback?.type}
          >
            {actor !== undefined ? (
              <>
                <div className="trick-layout">
                  {([2, 1, 3, 0] as const).map(seat => {
                    const groups = plays.filter(play => play.player === seat);
                    if (!groups.length) return null;
                    const count = groups.reduce((n, play) => n + maskToCards(play.combo.mask).length, 0);
                    return (
                      <div key={seat} className="trick-seat" data-owner={seat}
                        aria-label={seat === 0 ? 'Bạn' : TABLE_SEATS[seat].name}
                        style={{ '--count': count, '--steps': Math.max(1, count - 1), '--breaks': groups.length - 1 } as React.CSSProperties}>
                        {groups.map(play => (
                          <div key={play.combo.mask} className="trick-group" data-latest={play === latest}
                            data-cut={play.isCut} aria-current={play === latest}>
                            {maskToCards(play.combo.mask).map(cid => (
                              <div key={cid} className="trick-tile" data-tile={cid}>
                                <PlayingCard cardId={cid} compact />
                                {phase === 'collect' && <div className="card-back card-back--stacked" aria-hidden="true" />}
                              </div>
                            ))}
                          </div>
                        ))}
                      </div>
                    );
                  })}
                </div>
                <div className="center-trick__caption">
                  <span>
                    {actor === 0 ? 'Bạn' : TABLE_SEATS[actor].name} · {caption}
                    {playback?.type === 'Passed' && latest ? ` · Bài của ${latest.player === 0 ? 'bạn' : TABLE_SEATS[latest.player].name}` : ''}
                  </span>
                  {trick?.pendingCut && playback?.type !== 'Passed' ? (
                    <span className="center-trick__cut">
                      Chặt chồng +{trick.pendingCut.accumulatedPenalty}
                    </span>
                  ) : null}
                </div>
              </>
            ) : snapshot ? (
              <div className="center-trick__empty">
                <span className="felt-mark" aria-hidden="true">♠</span>
                {!phase && snapshot.public.phase === 'Terminal' ? myPlace ? 'Bạn về ' + myPlace.toLowerCase() : 'Ván đã kết thúc'
                  : phase === 'deal' ? 'Đang chia bài' : isHumanTurn ? 'Vòng mới — Đánh tự do' : 'Vòng mới'}
              </div>
            ) : (
              <div className="center-trick__start">
                {wasmReady ? (
                  <>
                  <div className="opening-deck" aria-hidden="true">
                    <i className="card-back card-back--stacked" />
                    <PlayingCard cardId={47} />
                    <PlayingCard cardId={44} />
                  </div>
                  <h1>Tiến Lên</h1>
                  <span className="opening-level">
                    Cấp {memoryLevel} · <select aria-label="Thể thức ván mới" value={gameMode}
                      onChange={e => onChangeGameMode?.(e.target.value as GameMode)}>
                      <option value="NhatNhiBaBet">Nhất – Nhì – Ba – Bét</option>
                      <option value="DemLa">Đếm lá</option>
                    </select>
                  </span>
                  <button
                    type="button"
                    className="btn btn--primary btn--start"
                    onClick={onStartRound}
                  >
                    Chia bài ván mới
                  </button>
                  </>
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
          data-winner={winner === 0}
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
            inert={!canSelect}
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
              <span className="center-trick__empty" aria-hidden={!myPlace}>
                {myPlace ? 'Bạn về ' + myPlace.toLowerCase() : '·'}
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
                      disabled={!canSelect}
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
                disabled={!!snapshot && !canSelect}
                aria-label={`Xếp bài (${sortMode === 'rank' ? 'Giá trị' : 'Chất'})`}
                onClick={handleCycleSort}
              >
                {selectedIds.length ? 'Xếp' : `Xếp bài (${sortMode === 'rank' ? 'Giá trị' : 'Chất'})`}
                <span className="kbd-hint">S</span>
              </button>
              {canSelect && selectedIds.length > 0 && (
                <>
                  <span className="selection-readout">
                    {selectedCombo ? formatComboKindVi(selectedCombo.kind) : `${selectedIds.length} lá`}
                  </span>
                  {choices.length > 1 && (
                    <button type="button" className="btn-link" onClick={() => {
                      const next = choices[(choiceIndex + 1) % choices.length]!;
                      remember({ ids: next.cards, anchor: current?.anchor });
                    }}>
                      Đổi {choiceIndex + 1}/{choices.length}
                    </button>
                  )}
                  <button type="button" className="btn-link" onClick={handleClearSelection}>
                    Bỏ chọn
                  </button>
                </>
              )}
              {canSelect && history.length > 0 && (
                <button type="button" className="btn-link" onClick={() => {
                  cue?.('pick');
                  setHistory(prev => prev.slice(0, -1));
                  setStatusMessage(null);
                }}>
                  Hoàn tác
                </button>
              )}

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
                  !canSelect || !selectedCombo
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
