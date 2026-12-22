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
    case 'Tactical':
      return payload.prompt;
    case 'CanBeat':
      return 'Nếu mở vòng bằng ' + formatComboLabel(payload.target) +
        ', một đối thủ có thể chặn hoặc chặt được không?';
    case 'PairOdds':
      return 'Nếu chia ngẫu nhiên bài chưa thấy theo số lá còn lại của từng đối thủ, xác suất ít nhất một người có từ hai lá ' +
        RANK_LABELS[payload.rank] + ' trở lên có vượt 50% không?';
    case 'FinishPlace':
      return payload.placement === 1 ? 'Ai đã về nhất trong ván này?' : 'Ai đã về nhì trong ván này?';
    case 'RemainingPlayers':
      return 'Hai người nào vẫn còn bài và đang tranh hạng ba?';
    case 'MissingSuit': {
      const rankStr = RANK_LABELS[payload.rank] ?? '?';
      return payload.polarity === 'Unseen'
        ? `Những chất nào của lá ${rankStr} vẫn chưa xuất hiện (ngoài tay bài của bạn)?`
        : `Những chất nào của lá ${rankStr} đã được đánh ra bàn?`;
    }
    case 'UnseenRankCount': {
      const rankStr = RANK_LABELS[payload.rank] ?? '?';
      return `Các đối thủ còn tổng cộng bao nhiêu lá ${rankStr}?`;
    }
    case 'OpponentCardCount':
      return `Đối thủ ${TABLE_SEATS[payload.seat].name} hiện đang cầm bao nhiêu lá bài?`;
    case 'BombHistory':
      return payload.askCutterSeat
        ? 'Loại hàng nào đã xuất hiện và ai là người chặt?'
        : 'Những loại hàng nào (3 Đôi thông, Tứ quý, 4+ Đôi thông) đã xuất hiện?';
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
      return 'Lá bài lẻ cao nhất ngoài tay bạn hiện vẫn chưa đánh ra là lá nào?';
    case 'PassOnCombo':
      return `Trong vòng #${payload.trickIndex + 1}, những đối thủ nào đã Bỏ lượt trước ${formatComboLabel(payload.facingCombo)}?`;
    case 'CurrentTrickPassLock':
      return `Trong vòng #${payload.trickIndex + 1} hiện tại, những ai đang bị khóa lượt?`;
    case 'CardPresenceSet':
      return 'Chọn tất cả các lá trong bộ 4 lá dưới đây đã được đánh ra bàn:';
    case 'RelativeOrderPair':
      return `Lá nào được đánh sớm hơn trong ván này: ${formatCardLabel(payload.cardA)} hay ${formatCardLabel(payload.cardB)}?`;
    case 'TrickSequence':
      return `Xếp lại đúng thứ tự đánh và bỏ lượt trong vòng #${payload.trickIndex + 1}:`;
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
  const pausedAt = useRef<number | null>(null);
  const submittedRef = useRef<boolean>(false);

  // null = no response. Zero is a deliberate choice, never a default.
  const [suitMask, setSuitMask] = useState<number | null>(null);
  const toggleSuit = (bit: number) => setSuitMask(m => ((m ?? 0) ^ bit) || null);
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

  useEffect(() => {
    if (!probe) return;
    openedAtRef.current = performance.now();
    pausedAt.current = document.hidden ? openedAtRef.current : null;
    submittedRef.current = false;
    setSubmitted(false);
    setSuitMask(null);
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

  useEffect(() => {
    if (!probe) return;
    const pause = () => { pausedAt.current ??= performance.now(); };
    const resume = () => {
      if (document.hidden) return pause();
      if (pausedAt.current !== null) {
        openedAtRef.current += performance.now() - pausedAt.current;
        pausedAt.current = null;
      }
    };
    document.addEventListener('visibilitychange', resume);
    window.addEventListener('pagehide', pause);
    window.addEventListener('pageshow', resume);
    return () => {
      document.removeEventListener('visibilitychange', resume);
      window.removeEventListener('pagehide', pause);
      window.removeEventListener('pageshow', resume);
    };
  }, [probe]);

  const currentAnswer = useMemo<ProbeAnswer | null>(() => {
    if (!probe) return null;
    const p = probe.payload;
    switch (p.type) {
      case 'MissingSuit':
        return suitMask === null ? null : { type: 'SuitMask', suitMask };
      case 'Tactical':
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
      case 'FinishPlace':
      case 'OwnerAttribution':
        return selectedSeat !== null ? { type: 'Seat', seat: selectedSeat } : null;
      case 'CanBeat':
      case 'PairOdds':
      case 'DeadCardQuad':
      case 'DeadCardStraight':
      case 'DeadCardConsecutivePairs':
        return boolVal !== null ? { type: 'Bool', value: boolVal } : null;
      case 'HighestUnseenBoss':
        return bossPicked
          ? { type: 'CardId', cardId: makeCardId(bossRank, bossSuit) }
          : null;
      case 'RemainingPlayers':
        return [1, 2, 4, 8].filter(bit => seatMask & bit).length === 2 ? { type: 'SeatMask', seatMask } : null;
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

  useEffect(() => {
    if (!probe || timerPolicy.type !== 'StrictTimed' || submitted) return;
    const interval = window.setInterval(() => {
      if (pausedAt.current !== null || document.hidden) return;
      const deadline = openedAtRef.current + probe.timeoutMs;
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

  useEffect(() => {
    if (!probe || submitted) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (probe.payload.type === 'MissingSuit') {
        if (/^[1-4]$/.test(e.key)) toggleSuit(1 << (Number(e.key) - 1));
        if (e.key === '0' && probe.payload.polarity === 'Unseen') setSuitMask(0);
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
      case 'Tactical': {
        const max = p.code === 1 ? 4 : p.code === 2 ? 39 : 13;
        const choices = p.options.length ? p.options : Array.from({length: max + 1}, (_, n) => String(n));
        const cols = p.options.length ? (choices.some(s => s.length > 18) ? 1 : 2)
          : 5;
        return (
          <div className="probe-grid" role="group" aria-label="Chọn đáp án"
            style={{ gridTemplateColumns: 'repeat(' + cols + ', minmax(0, 1fr))' }}>
            {choices.map((label, n) => (
              <button key={n} type="button" className="probe-choice"
                style={{paddingInline: 2, overflowWrap:'anywhere'}}
                aria-pressed={countVal === n} disabled={submitted} onClick={() => setCountVal(n)}>
                {label}
              </button>
            ))}
          </div>
        );
      }
      case 'MissingSuit':
        return (
          <div className="probe-grid probe-grid--cols-2" role="group" aria-label="Chọn chất">
            {([0, 1, 2, 3] as Suit[]).map((suit, idx) => {
              const bit = 1 << suit;
              const pressed = ((suitMask ?? 0) & bit) !== 0;
              return (
                <button
                  key={suit}
                  type="button"
                  className="probe-choice"
                  aria-pressed={pressed}
                  disabled={submitted}
                  onClick={() => toggleSuit(bit)}
                >
                  <span style={{ color: suit >= 2 ? 'var(--accent-crimson-ink)' : undefined }}>
                    <SuitIcon suit={suit} size={15} />
                  </span>
                  <span>{SUIT_NAMES_VI[suit]}</span>
                  <span className="kbd-hint">{idx + 1}</span>
                </button>
              );
            })}
            {p.polarity === 'Unseen' && (
              <button type="button" className="probe-choice" style={{ gridColumn: '1 / -1' }}
                aria-pressed={suitMask === 0} disabled={submitted} onClick={() => setSuitMask(0)}>
                Không còn lá nào
              </button>
            )}
          </div>
        );

      case 'UnseenRankCount':
      case 'OpponentCardCount': {
        const maxN = p.type === 'UnseenRankCount' ? 4 : 13;
        return (
          <div
            className={`probe-grid ${
              maxN === 4 ? 'probe-grid--cols-5' : 'probe-grid--cols-7'
            }`}
            role="group"
            aria-label="Chọn số lượng"
          >
            {Array.from({ length: maxN + 1 }).map((_, n) => (
              <button
                key={n}
                type="button"
                className="probe-choice mono"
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
            <div className="probe-grid probe-grid--cols-2" role="group" aria-label="Loại hàng đã ra">
              <button
                type="button"
                className="probe-choice"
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
                    className="probe-choice"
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
              <div className="probe-grid probe-grid--cols-2" role="group" aria-label="Người chặt">
                {([1, 2, 3, 0] as PlayerId[]).map((seat) => (
                  <button
                    key={seat}
                    type="button"
                    className="probe-choice"
                    aria-pressed={cutterSeat === seat}
                    disabled={submitted}
                    onClick={() => setCutterSeat(seat)}
                  >
                    {seat === 0 ? 'Bạn' : TABLE_SEATS[seat].name}
                  </button>
                ))}
              </div>
            ) : null}
          </div>
        );
      }

      case 'FinishPlace':
      case 'OwnerAttribution':
        return (
          <div className={p.type === 'FinishPlace' ? 'probe-grid probe-grid--cols-2' : 'probe-grid probe-grid--cols-3'}
            role="group" aria-label="Chọn người chơi">
            {((p.type === 'FinishPlace' ? [0, 1, 2, 3] : [1, 2, 3]) as PlayerId[]).map((seat) => (
              <button
                key={seat}
                type="button"
                className="probe-choice"
                aria-pressed={selectedSeat === seat}
                disabled={submitted}
                onClick={() => setSelectedSeat(seat)}
              >
                {seat === 0 ? 'Bạn' : TABLE_SEATS[seat].name}
              </button>
            ))}
          </div>
        );

      case 'CanBeat':
      case 'PairOdds':
      case 'DeadCardQuad':
      case 'DeadCardStraight':
      case 'DeadCardConsecutivePairs':
        return (
          <div className="probe-grid probe-grid--cols-2" role="group" aria-label="Đánh giá lá chết">
            <button
              type="button"
              className="probe-choice"
              aria-pressed={boolVal === true}
              disabled={submitted}
              onClick={() => setBoolVal(true)}
            >
              {p.type === 'PairOdds' ? 'Trên 50%' : 'Có thể'}
            </button>
            <button
              type="button"
              className="probe-choice"
              aria-pressed={boolVal === false}
              disabled={submitted}
              onClick={() => setBoolVal(false)}
            >
              {p.type === 'PairOdds' ? 'Từ 50% trở xuống' : 'Không thể'}
            </button>
          </div>
        );

      case 'HighestUnseenBoss':
        return (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div className="probe-grid probe-grid--ranks" role="group" aria-label="Chọn giá trị lá Boss">
              {RANK_LABELS.map((label, rIdx) => {
                const r = rIdx as Rank;
                return (
                  <button
                    key={r}
                    type="button"
                    className="probe-choice mono"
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
            <div className="probe-grid probe-grid--cols-2" role="group" aria-label="Chọn chất lá Boss">
              {([0, 1, 2, 3] as Suit[]).map((s) => (
                <button
                  key={s}
                  type="button"
                  className="probe-choice"
                  aria-pressed={bossPicked && bossSuit === s}
                  disabled={submitted}
                  onClick={() => {
                    setBossSuit(s);
                    setBossPicked(true);
                  }}
                >
                  <span style={{ color: s >= 2 ? 'var(--accent-crimson-ink)' : undefined }}>
                    <SuitIcon suit={s} size={14} />
                  </span>
                  <span>{SUIT_NAMES_VI[s]}</span>
                </button>
              ))}
            </div>
          </div>
        );

      case 'RemainingPlayers':
      case 'PassOnCombo':
      case 'CurrentTrickPassLock':
        return (
          <div className={p.type === 'RemainingPlayers' ? 'probe-grid probe-grid--cols-2' : 'probe-grid probe-grid--cols-3'}
            role="group" aria-label={p.type === 'RemainingPlayers' ? 'Chọn hai người' : 'Chọn các đối thủ đã Pass'}>
            {((p.type === 'RemainingPlayers' ? [0, 1, 2, 3] : [1, 2, 3]) as PlayerId[]).map((seat) => {
              const bit = 1 << seat;
              return (
                <button
                  key={seat}
                  type="button"
                  className="probe-choice"
                  aria-pressed={(seatMask & bit) !== 0}
                  disabled={submitted}
                  onClick={() => setSeatMask((m) => m ^ bit)}
                >
                  {seat === 0 ? 'Bạn' : TABLE_SEATS[seat].name}
                </button>
              );
            })}
          </div>
        );

      case 'CardPresenceSet':
        return (
          <div className="probe-grid probe-grid--cols-2" role="group" aria-label="Chọn các lá đã đánh">
            {p.cards.map((cid: CardId, idx: number) => {
              const bit = 1 << idx;
              const active = (subsetMask & bit) !== 0;
              return (
                <button
                  key={cid}
                  type="button"
                  className="probe-choice probe-choice--card"
                  aria-pressed={active}
                  disabled={submitted}
                  onClick={() => setSubsetMask((m) => m ^ bit)}
                >
                  <PlayingCard cardId={cid} compact />
                  <span>{active ? 'Đã ra' : 'Chưa chọn'}</span>
                </button>
              );
            })}
          </div>
        );

      case 'RelativeOrderPair':
        return (
          <div className="probe-grid probe-grid--cols-2" role="group" aria-label="Chọn lá ra trước">
            {[p.cardA, p.cardB].map((cid, idx) => (
              <button
                key={cid}
                type="button"
                className="probe-choice probe-choice--card"
                aria-pressed={earlierChoice === idx}
                disabled={submitted}
                onClick={() => setEarlierChoice(idx as 0 | 1)}
              >
                <PlayingCard cardId={cid} compact />
                <span>Ra trước ({formatCardLabel(cid)})</span>
              </button>
            ))}
          </div>
        );

      case 'TrickSequence':
        return (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div className="probe-sequence-slots" aria-label="Thứ tự bạn đang xếp">
              <span className="editorial-heading">
                Thứ tự đã xếp ({orderedIndices.length}/{p.candidateChips.length})
              </span>
              {orderedIndices.length === 0 ? (
                <span className="setting-hint">
                  Chạm từng nước đi bên dưới theo đúng thứ tự thời gian.
                </span>
              ) : (
                <div className="probe-sequence-list">
                  {orderedIndices.map((chipIdx, orderPos) => {
                    const chip = p.candidateChips[chipIdx];
                    if (!chip) return null;
                    return (
                      <button
                        key={`${chipIdx}-${orderPos}`}
                        type="button"
                        className="probe-choice mono"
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

            <div className="probe-grid probe-grid--cols-2" role="group" aria-label="Các nước đi trong vòng">
              {p.candidateChips.map((chip, chipIdx) => {
                const used = orderedIndices.includes(chipIdx);
                return (
                  <button
                    key={chipIdx}
                    type="button"
                    className="probe-choice"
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
            <span className="probe-eyebrow">
              Cấp {memoryLevel} · {probe.payload.type === 'Tactical'
                ? 'T0' + probe.payload.code + ([6, 7].includes(probe.payload.code) ? ' · Ước lượng' : '')
                : probe.payload.type === 'PairOdds' ? 'Xác suất'
                : ['CanBeat', 'DeadCardQuad', 'DeadCardConsecutivePairs'].includes(probe.payload.type)
                  ? 'Khả năng' : ['UnseenRankCount', 'OpponentCardCount'].includes(probe.payload.type)
                    ? 'Đếm chính xác' : 'Kiểm tra trí nhớ'}
              {strictBlindProbeHand ? ' · Mù tay bài' : ''}
            </span>

            <span className="probe-timer mono" aria-live="off">
              {timerPolicy.type === 'StrictTimed'
                ? `${(remainingMs / 1000).toFixed(1)}s`
                : 'Tự do'}
            </span>
          </div>

          {timerPolicy.type === 'StrictTimed' ? (
            <div className="probe-timer-track" aria-hidden="true">
              <div
                className={`probe-timer-fill ${isUrgent ? 'probe-timer-fill--urgent' : ''}`}
                style={{ width: `${progressRatio}%` }}
              />
            </div>
          ) : null}

          <h2 id="probe-modal-title" className="probe-prompt">
            {promptText}
          </h2>

          {['CanBeat', 'DeadCardQuad', 'DeadCardConsecutivePairs'].includes(probe.payload.type) &&
            <p className="setting-hint">Xét bài chưa thấy và sức chứa từng tay. “Có thể” nghĩa là chưa loại trừ được.</p>}
          {renderInputControls()}

          {assistanceMode === 'DrillFocused' && immediateFeedback ? (
            <div
              className={`probe-feedback ${
                immediateFeedback.isCorrect
                  ? 'probe-feedback--ok'
                  : 'probe-feedback--err'
              }`}
              role="status"
            >
              {immediateFeedback.isCorrect
                ? 'Chính xác'
                : `Chưa khớp (${immediateFeedback.primaryError ?? 'Mismatch'})`}
            </div>
          ) : null}

          <footer className="probe-dialog__footer">
            <span className="setting-hint">
              {assistanceMode === 'DrillFocused'
                ? 'Luyện tập'
                : 'Trả lời một lần'}
            </span>

            <div className="probe-dialog__actions">
              {onDismissPreview ? (
                <button
                  type="button"
                  className="btn-link"
                  onClick={onDismissPreview}
                >
                  Đóng mẫu
                </button>
              ) : null}
              <button
                type="button"
                className="btn btn--primary"
                disabled={submitted || currentAnswer === null}
                onClick={() => commitSubmission(false)}
              >
                Xác nhận
              </button>
            </div>
          </footer>
        </div>
      </dialog>
    </>
  );
};
