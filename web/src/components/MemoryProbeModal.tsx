import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AssistanceMode,
  CardId,
  MemoryErrorKind,
  MemoryLevel,
  PlayerId,
  ProbeAnswer,
  ProbeInstance,
  ProbePayload,
  Rank,
  Suit,
  TABLE_SEATS,
  TimerPolicy,
  TrickStep,
} from '../types/protocol.ts';
import {
  formatCardLabel,
  formatComboLabel,
  makeCardId,
  RANK_LABELS,
  SUIT_NAMES_VI,
} from '../utils/cards.ts';
import { PlayingCard, SuitIcon } from './PlayingCard.tsx';

export interface MemoryProbeModalProps {
  probe: ProbeInstance | null;
  memoryLevel: MemoryLevel;
  assistanceMode: AssistanceMode;
  timerPolicy: TimerPolicy;
  strictBlindProbeHand: boolean;
  immediateFeedback?: {
    isCorrect: boolean;
    expected: ProbeAnswer;
    primaryError: MemoryErrorKind | null;
  } | null;
  onSubmit: (
    probeId: number,
    answer: ProbeAnswer | null,
    latencyMs: number,
    timedOut: boolean,
  ) => void;
  onDismissPreview?: () => void;
}

function buildQuestionPrompt(payload: ProbePayload): string {
  switch (payload.type) {
    case 'MissingSuit': {
      const rankStr = RANK_LABELS[payload.rank] ?? '?';
      return payload.polarity === 'Unseen'
        ? `Những chất nào của lá ${rankStr} VẪN CHƯA RA (không nằm trên bài bạn và chưa đánh)?`
        : `Những chất nào của lá ${rankStr} ĐÃ ĐƯỢC ĐÁNH ra bàn?`;
    }
    case 'UnseenRankCount': {
      const rankStr = RANK_LABELS[payload.rank] ?? '?';
      return `Còn bao nhiêu lá ${rankStr} CHƯA XUẤT HIỆN bên ngoài tay bài của bạn?`;
    }
    case 'OpponentCardCount':
      return `Đối thủ ${TABLE_SEATS[payload.seat].name} hiện đang cầm bao nhiêu lá bài?`;
    case 'BombHistory':
      return payload.askCutterSeat
        ? 'Loại hàng (Tứ quý / Đôi thông) nào đã xuất hiện và ai là người chặt?'
        : 'Những loại hàng nào (3 Đôi thông, Tứ quý, 4+ Đôi thông) đã xuất hiện từ đầu ván?';
    case 'OwnerAttribution':
      return `Ai là người đã đánh lá ${formatCardLabel(payload.cardId)}?`;
    case 'DeadCardQuad':
      return `Đối thủ có thể còn Tứ quý ${RANK_LABELS[payload.rank]} không?`;
    case 'DeadCardStraight': {
      const start = RANK_LABELS[payload.startRank] ?? '?';
      const end = RANK_LABELS[payload.startRank + payload.len - 1] ?? '?';
      return `Đối thủ có thể còn Sảnh ${start}–${end} (${payload.len} lá) không?`;
    }
    case 'DeadCardConsecutivePairs': {
      const start = RANK_LABELS[payload.startRank] ?? '?';
      const end = RANK_LABELS[payload.startRank + payload.numPairs - 1] ?? '?';
      return `Đối thủ có thể còn ${payload.numPairs} Đôi thông (${start}..${end}) không?`;
    }
    case 'HighestUnseenBoss':
      return 'Lá bài lẻ CAO NHẤT ngoài tay bạn hiện vẫn chưa đánh ra là lá nào?';
    case 'PassOnCombo':
      return `Trong vòng #${payload.trickIndex + 1}, những đối thủ nào đã Bỏ lượt trước ${formatComboLabel(payload.facingCombo)}?`;
    case 'CurrentTrickPassLock':
      return `Trong vòng #${payload.trickIndex + 1} hiện tại, những đối thủ nào đang bị khóa lượt (đã Pass)?`;
    case 'CardPresenceSet':
      return 'Chọn TẤT CẢ các lá trong bộ 4 lá dưới đây ĐÃ ĐƯỢC ĐÁNH ra bàn:';
    case 'RelativeOrderPair':
      return `Lá nào được đánh SỚM HƠN trong ván này: ${formatCardLabel(payload.cardA)} hay ${formatCardLabel(payload.cardB)}?`;
    case 'TrickSequence':
      return `Tái dựng đúng thứ tự đánh/bỏ lượt trong vòng #${payload.trickIndex + 1} từ người mở vòng đến cuối:`;
  }
}

function stepLabel(step: TrickStep): string {
  const seatName = TABLE_SEATS[step.player].name;
  if (step.type === 'Pass') {
    return `${seatName}: Bỏ lượt`;
  }
  return `${seatName}: ${formatComboLabel(step.combo)}${step.isCut ? ' [Chặt]' : ''}`;
}

export const MemoryProbeModal: React.FC<MemoryProbeModalProps> = ({
  probe,
  memoryLevel,
  assistanceMode,
  timerPolicy,
  strictBlindProbeHand,
  immediateFeedback,
  onSubmit,
  onDismissPreview,
}) => {
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const openedAtRef = useRef<number>(performance.now());
  const submittedRef = useRef<boolean>(false);

  // Answer state buffers across all 10 ProbeAnswer variants
  const [suitMask, setSuitMask] = useState<number>(0);
  const [countVal, setCountVal] = useState<number | null>(null);
  const [bombKindsMask, setBombKindsMask] = useState<number>(0);
  const [cutterSeat, setCutterSeat] = useState<PlayerId | null>(null);
  const [selectedSeat, setSelectedSeat] = useState<PlayerId | null>(null);
  const [seatMask, setSeatMask] = useState<number>(0);
  const [boolVal, setBoolVal] = useState<boolean | null>(null);
  const [bossRank, setBossRank] = useState<Rank>(12);
  const [bossSuit, setBossSuit] = useState<Suit>(3);
  const [bossPicked, setBossPicked] = useState<boolean>(false);
  const [subsetMask, setSubsetMask] = useState<number>(0);
  const [earlierChoice, setEarlierChoice] = useState<0 | 1 | null>(null);
  const [orderedIndices, setOrderedIndices] = useState<number[]>([]);

  const [remainingMs, setRemainingMs] = useState<number>(probe?.timeoutMs ?? 0);
  const [submitted, setSubmitted] = useState<boolean>(false);

  // Reset local state whenever a new probe arrives
  useEffect(() => {
    if (!probe) return;
    openedAtRef.current = performance.now();
    submittedRef.current = false;
    setSubmitted(false);
    setSuitMask(0);
    setCountVal(null);
    setBombKindsMask(0);
    setCutterSeat(null);
    setSelectedSeat(null);
    setSeatMask(0);
    setBoolVal(null);
    setBossRank(12);
    setBossSuit(3);
    setBossPicked(false);
    setSubsetMask(0);
    setEarlierChoice(null);
    setOrderedIndices([]);
    setRemainingMs(probe.timeoutMs);
  }, [probe]);

  // Native <dialog>.showModal() lifecycle
  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;

    if (probe) {
      if (!dialog.open) {
        if (typeof dialog.showModal === 'function') {
          dialog.showModal();
        } else {
          dialog.setAttribute('open', '');
        }
      }
    } else if (dialog.open) {
      if (typeof dialog.close === 'function') {
        dialog.close();
      } else {
        dialog.removeAttribute('open');
      }
    }
  }, [probe]);

  const currentAnswer = useMemo<ProbeAnswer | null>(() => {
    if (!probe) return null;
    const p = probe.payload;
    switch (p.type) {
      case 'MissingSuit':
        return { type: 'SuitMask', suitMask };
      case 'UnseenRankCount':
      case 'OpponentCardCount':
        return countVal !== null ? { type: 'Count', count: countVal } : null;
      case 'BombHistory':
        if (p.askCutterSeat && bombKindsMask !== 0 && cutterSeat === null) {
          return null;
        }
        return {
          type: 'BombMaskAndSeat',
          bombKindsMask,
          cutterSeat: p.askCutterSeat && bombKindsMask !== 0 ? cutterSeat : null,
        };
      case 'OwnerAttribution':
        return selectedSeat !== null ? { type: 'Seat', seat: selectedSeat } : null;
      case 'DeadCardQuad':
      case 'DeadCardStraight':
      case 'DeadCardConsecutivePairs':
        return boolVal !== null ? { type: 'Bool', value: boolVal } : null;
      case 'HighestUnseenBoss':
        return bossPicked
          ? { type: 'CardId', cardId: makeCardId(bossRank, bossSuit) }
          : null;
      case 'PassOnCombo':
      case 'CurrentTrickPassLock':
        return { type: 'SeatMask', seatMask };
      case 'CardPresenceSet':
        return { type: 'SubsetMask', subsetMask };
      case 'RelativeOrderPair':
        return earlierChoice !== null
          ? { type: 'EarlierCardChoice', choice: earlierChoice }
          : null;
      case 'TrickSequence':
        return orderedIndices.length === p.candidateChips.length
          ? { type: 'OrderedTrickSteps', indices: orderedIndices }
          : null;
    }
  }, [
    probe,
    suitMask,
    countVal,
    bombKindsMask,
    cutterSeat,
    selectedSeat,
    boolVal,
    bossPicked,
    bossRank,
    bossSuit,
    seatMask,
    subsetMask,
    earlierChoice,
    orderedIndices,
  ]);

  const commitSubmission = useCallback(
    (timedOut: boolean) => {
      if (!probe || submittedRef.current) return;
      submittedRef.current = true;
      setSubmitted(true);
      const latencyMs = Math.max(
        1,
        Math.round(performance.now() - openedAtRef.current),
      );
      onSubmit(probe.probeId, currentAnswer, latencyMs, timedOut);
    },
    [probe, currentAnswer, onSubmit],
  );

  // StrictTimed countdown loop (120ms tick reduces mobile Safari battery draw)
  useEffect(() => {
    if (!probe || timerPolicy.type !== 'StrictTimed' || submitted) return;
    const deadline = openedAtRef.current + probe.timeoutMs;
    const interval = window.setInterval(() => {
      const left = Math.max(0, Math.round(deadline - performance.now()));
      setRemainingMs(left);
      if (left <= 0) {
        window.clearInterval(interval);
        if (timerPolicy.autoSubmitOnExpire) {
          commitSubmission(true);
        }
      }
    }, 120);

    return () => window.clearInterval(interval);
  }, [probe, timerPolicy, submitted, commitSubmission]);

  // Keyboard shortcuts inside probe modal: 1-4 for suit chips, Enter to submit
  useEffect(() => {
    if (!probe || submitted) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (probe.payload.type === 'MissingSuit') {
        if (e.key === '1') setSuitMask((m) => m ^ 1);
        if (e.key === '2') setSuitMask((m) => m ^ 2);
        if (e.key === '3') setSuitMask((m) => m ^ 4);
        if (e.key === '4') setSuitMask((m) => m ^ 8);
      }
      if (e.key === 'Enter' && currentAnswer !== null) {
        e.preventDefault();
        commitSubmission(false);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [probe, submitted, currentAnswer, commitSubmission]);

  if (!probe) {
    return <dialog ref={dialogRef} className="probe-dialog" aria-hidden="true" />;
  }

  const promptText = buildQuestionPrompt(probe.payload);
  const progressRatio =
    probe.timeoutMs > 0
      ? Math.max(0, Math.min(100, (remainingMs / probe.timeoutMs) * 100))
      : 100;
  const isUrgent = timerPolicy.type === 'StrictTimed' && remainingMs <= 1800;

  const renderInputControls = () => {
    const p = probe.payload;
    switch (p.type) {
      case 'MissingSuit':
        return (
          <div className="probe-grid" role="group" aria-label="Chọn chất">
            {([0, 1, 2, 3] as Suit[]).map((suit, idx) => {
              const bit = 1 << suit;
              const pressed = (suitMask & bit) !== 0;
              return (
                <button
                  key={suit}
                  type="button"
                  className="probe-chip"
                  style={{ whiteSpace: 'nowrap' }}
                  aria-pressed={pressed}
                  disabled={submitted}
                  onClick={() => setSuitMask((m) => m ^ bit)}
                >
                  <span style={{ color: suit >= 2 ? 'var(--accent-crimson)' : undefined }}>
                    <SuitIcon suit={suit} size={15} />
                  </span>
                  <span>{SUIT_NAMES_VI[suit]}</span>
                  <span className="kbd-hint">{idx + 1}</span>
                </button>
              );
            })}
          </div>
        );

      case 'UnseenRankCount':
      case 'OpponentCardCount': {
        const maxN = p.type === 'UnseenRankCount' ? 4 : 13;
        return (
          <div className="probe-grid" role="group" aria-label="Chọn số lượng">
            {Array.from({ length: maxN + 1 }).map((_, n) => (
              <button
                key={n}
                type="button"
                className="probe-chip mono"
                aria-pressed={countVal === n}
                disabled={submitted}
                onClick={() => setCountVal(n)}
              >
                {n}
              </button>
            ))}
          </div>
        );
      }

      case 'BombHistory': {
        const bombTypes = [
          { bit: 1, label: '3 Đôi thông' },
          { bit: 2, label: 'Tứ quý' },
          { bit: 4, label: '4+ Đôi thông' },
        ];
        return (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div className="probe-grid" role="group" aria-label="Loại hàng đã ra">
              <button
                type="button"
                className="probe-chip"
                aria-pressed={bombKindsMask === 0}
                disabled={submitted}
                onClick={() => setBombKindsMask(0)}
              >
                Chưa có hàng
              </button>
              {bombTypes.map((bt) => {
                const active = (bombKindsMask & bt.bit) !== 0;
                return (
                  <button
                    key={bt.bit}
                    type="button"
                    className="probe-chip"
                    aria-pressed={active}
                    disabled={submitted}
                    onClick={() => setBombKindsMask((m) => m ^ bt.bit)}
                  >
                    {bt.label}
                  </button>
                );
              })}
            </div>
            {p.askCutterSeat ? (
              <div className="probe-grid" role="group" aria-label="Người chặt">
                {([1, 2, 3, 0] as PlayerId[]).map((seat) => (
                  <button
                    key={seat}
                    type="button"
                    className="probe-chip"
                    aria-pressed={cutterSeat === seat}
                    disabled={submitted}
                    onClick={() => setCutterSeat(seat)}
                  >
                    {TABLE_SEATS[seat].name}
                  </button>
                ))}
              </div>
            ) : null}
          </div>
        );
      }

      case 'OwnerAttribution':
        return (
          <div className="probe-grid" role="group" aria-label="Chọn đối thủ">
            {([1, 2, 3] as PlayerId[]).map((seat) => (
              <button
                key={seat}
                type="button"
                className="probe-chip"
                aria-pressed={selectedSeat === seat}
                disabled={submitted}
                onClick={() => setSelectedSeat(seat)}
              >
                {TABLE_SEATS[seat].name}
              </button>
            ))}
          </div>
        );

      case 'DeadCardQuad':
      case 'DeadCardStraight':
      case 'DeadCardConsecutivePairs':
        return (
          <div className="probe-grid" role="group" aria-label="Đánh giá lá chết">
            <button
              type="button"
              className="probe-chip"
              aria-pressed={boolVal === true}
              disabled={submitted}
              onClick={() => setBoolVal(true)}
            >
              Có thể còn (Chưa chết)
            </button>
            <button
              type="button"
              className="probe-chip"
              aria-pressed={boolVal === false}
              disabled={submitted}
              onClick={() => setBoolVal(false)}
            >
              Không thể (Đã chết)
            </button>
          </div>
        );

      case 'HighestUnseenBoss':
        return (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div className="probe-grid" role="group" aria-label="Chọn giá trị lá Boss">
              {RANK_LABELS.map((label, rIdx) => {
                const r = rIdx as Rank;
                return (
                  <button
                    key={r}
                    type="button"
                    className="probe-chip mono"
                    aria-pressed={bossPicked && bossRank === r}
                    disabled={submitted}
                    onClick={() => {
                      setBossRank(r);
                      setBossPicked(true);
                    }}
                  >
                    {label}
                  </button>
                );
              })}
            </div>
            <div className="probe-grid" role="group" aria-label="Chọn chất lá Boss">
              {([0, 1, 2, 3] as Suit[]).map((s) => (
                <button
                  key={s}
                  type="button"
                  className="probe-chip"
                  aria-pressed={bossPicked && bossSuit === s}
                  disabled={submitted}
                  onClick={() => {
                    setBossSuit(s);
                    setBossPicked(true);
                  }}
                >
                  <span style={{ color: s >= 2 ? 'var(--accent-crimson)' : undefined }}>
                    <SuitIcon suit={s} size={14} />
                  </span>
                  <span>{SUIT_NAMES_VI[s]}</span>
                </button>
              ))}
            </div>
          </div>
        );

      case 'PassOnCombo':
      case 'CurrentTrickPassLock':
        return (
          <div className="probe-grid" role="group" aria-label="Chọn các đối thủ đã Pass">
            {([1, 2, 3] as PlayerId[]).map((seat) => {
              const bit = 1 << seat;
              return (
                <button
                  key={seat}
                  type="button"
                  className="probe-chip"
                  aria-pressed={(seatMask & bit) !== 0}
                  disabled={submitted}
                  onClick={() => setSeatMask((m) => m ^ bit)}
                >
                  {TABLE_SEATS[seat].name}
                </button>
              );
            })}
          </div>
        );

      case 'CardPresenceSet':
        return (
          <div className="probe-grid" role="group" aria-label="Chọn các lá đã đánh">
            {p.cards.map((cid: CardId, idx: number) => {
              const bit = 1 << idx;
              const active = (subsetMask & bit) !== 0;
              return (
                <button
                  key={cid}
                  type="button"
                  className="probe-chip"
                  aria-pressed={active}
                  disabled={submitted}
                  onClick={() => setSubsetMask((m) => m ^ bit)}
                  style={{ flexDirection: 'column', padding: 10 }}
                >
                  <PlayingCard cardId={cid} compact />
                  <span className="mono">{active ? 'Đã ra' : 'Chưa chọn'}</span>
                </button>
              );
            })}
          </div>
        );

      case 'RelativeOrderPair':
        return (
          <div className="probe-grid" role="group" aria-label="Chọn lá ra trước">
            {[p.cardA, p.cardB].map((cid, idx) => (
              <button
                key={cid}
                type="button"
                className="probe-chip"
                aria-pressed={earlierChoice === idx}
                disabled={submitted}
                onClick={() => setEarlierChoice(idx as 0 | 1)}
                style={{ flexDirection: 'column', padding: 10 }}
              >
                <PlayingCard cardId={cid} compact />
                <span className="mono">Ra trước ({formatCardLabel(cid)})</span>
              </button>
            ))}
          </div>
        );

      case 'TrickSequence':
        return (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div className="probe-sequence-slots" aria-label="Thứ tự bạn đang xếp">
              <span className="kpi-card__label">
                Thứ tự đã xếp ({orderedIndices.length}/{p.candidateChips.length})
              </span>
              {orderedIndices.length === 0 ? (
                <span style={{ color: 'var(--text-muted)', fontSize: 12 }}>
                  Nhấn vào từng nước đi bên dưới theo đúng thứ tự thời gian.
                </span>
              ) : (
                <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                  {orderedIndices.map((chipIdx, orderPos) => {
                    const chip = p.candidateChips[chipIdx];
                    if (!chip) return null;
                    return (
                      <button
                        key={`${chipIdx}-${orderPos}`}
                        type="button"
                        className="probe-chip mono"
                        disabled={submitted}
                        onClick={() =>
                          setOrderedIndices((prev) =>
                            prev.filter((_, i) => i !== orderPos),
                          )
                        }
                      >
                        #{orderPos + 1} {stepLabel(chip)} ×
                      </button>
                    );
                  })}
                </div>
              )}
            </div>

            <div className="probe-grid" role="group" aria-label="Các nước đi trong vòng">
              {p.candidateChips.map((chip, chipIdx) => {
                const used = orderedIndices.includes(chipIdx);
                return (
                  <button
                    key={chipIdx}
                    type="button"
                    className="probe-chip"
                    aria-pressed={used}
                    disabled={submitted || used}
                    onClick={() => setOrderedIndices((prev) => [...prev, chipIdx])}
                  >
                    {stepLabel(chip)}
                  </button>
                );
              })}
            </div>
          </div>
        );
    }
  };

  return (
    <>
      <div className="probe-curtain-overlay" aria-hidden="true" />
      <dialog
        ref={dialogRef}
        className="probe-dialog"
        aria-labelledby="probe-modal-title"
        onCancel={(e) => {
          if (timerPolicy.type === 'StrictTimed' && !onDismissPreview) {
            e.preventDefault();
          } else {
            onDismissPreview?.();
          }
        }}
      >
        <div className="probe-dialog__body">
          <div className="probe-dialog__header">
            <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
              <span className="pill pill--gold">L{memoryLevel} Probe</span>
              <span className="pill mono">{probe.kind}</span>
              {strictBlindProbeHand ? (
                <span className="pill pill--crimson">Strict Blind</span>
              ) : null}
            </div>

            <span className="mono" aria-live="off">
              {timerPolicy.type === 'StrictTimed'
                ? `${(remainingMs / 1000).toFixed(1)}s`
                : 'Untimed'}
            </span>
          </div>

          {timerPolicy.type === 'StrictTimed' ? (
            <progress
              className={`probe-progress ${isUrgent ? 'probe-progress--urgent' : ''}`}
              max={100}
              value={progressRatio}
              aria-label="Thời gian trả lời còn lại"
            />
          ) : null}

          <h2 id="probe-modal-title" className="probe-prompt">
            {promptText}
          </h2>

          {renderInputControls()}

          {assistanceMode === 'DrillFocused' && immediateFeedback ? (
            <div
              className={`toast-status ${
                immediateFeedback.isCorrect ? 'pill--emerald' : 'pill--crimson'
              }`}
              role="status"
            >
              {immediateFeedback.isCorrect
                ? 'Chính xác (Immediate Drill Feedback)'
                : `Chưa khớp — Lỗi chính: ${immediateFeedback.primaryError ?? 'Mismatch'}`}
            </div>
          ) : null}

          <div
            style={{
              display: 'flex',
              justifyContent: 'space-between',
              alignItems: 'center',
              gap: 12,
              paddingTop: 8,
              borderTop: '1px solid var(--border-hairline)',
            }}
          >
            <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}>
              {assistanceMode === 'DrillFocused'
                ? '1 lượt xác nhận · Drill Mode'
                : '1 lượt xác nhận · Không gợi ý giữa trận'}
            </span>

            <div style={{ display: 'flex', gap: 8 }}>
              {onDismissPreview ? (
                <button
                  type="button"
                  className="btn btn--ghost btn--sm"
                  onClick={onDismissPreview}
                >
                  Đóng Preview
                </button>
              ) : null}
              <button
                type="button"
                className="btn btn--primary"
                disabled={submitted || currentAnswer === null}
                onClick={() => commitSubmission(false)}
              >
                Xác nhận (1 lần)
              </button>
            </div>
          </div>
        </div>
      </dialog>
    </>
  );
};
