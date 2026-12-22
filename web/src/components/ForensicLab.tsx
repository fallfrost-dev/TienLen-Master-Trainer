import React, { useEffect, useMemo, useState } from 'react';
import {
  TacticalProgress,
  CardId,
  computeLatencyWeightedScore,
  gradeForScore,
  MatchForensicReport,
  MEMORY_ERROR_ORDER,
  MemoryErrorKind,
  PlayerId,
  ProbeInstance,
  Rank,
  Suit,
  TABLE_SEATS,
} from '../types/protocol.ts';
import {
  formatCardLabel,
  formatComboLabel,
  makeCardId,
  maskHasCard,
  maskToCards,
  RANK_LABELS,
  SUIT_SYMBOLS,
} from '../utils/cards.ts';
import { SAMPLE_FORENSIC_REPORT } from '../utils/sampleData.ts';
import { finishOrder, places } from '../utils/placements.ts';
import { StoredMatchRecord } from '../utils/storage.ts';

import {rollingRating, TACTICAL_ERRORS} from '../utils/tactical.ts';

export interface ForensicLabProps {
  children?: React.ReactNode;
  progress?: TacticalProgress;
  report: MatchForensicReport | null;
  matchHistory?: StoredMatchRecord[];
}

const ERROR_LABELS: Record<MemoryErrorKind, { vi: string; en: string }> = {
  MissedPig: { vi: 'Quên Heo (2♠♣♦♥)', en: 'MissedPig' },
  SuitConfusion: { vi: 'Nhầm chất (♦↔♥ / ♠↔♣)', en: 'SuitConfusion' },
  OwnerAttributionError: { vi: 'Nhầm người đánh', en: 'OwnerAttribution' },
  OrderSequenceError: { vi: 'Nhầm thứ tự trước/sau', en: 'OrderSequence' },
  PhantomCardRecall: { vi: 'Ảo giác lá còn/đã ra', en: 'PhantomRecall' },
  PassInferenceBlindness: { vi: 'Bỏ sót tín hiệu Pass', en: 'PassBlindness' },
};

function recallResult({payload: p, expected: a, kind}: ProbeInstance): string {
  if (a?.type === 'Count') {
    if (p.type === 'Tactical') return p.prompt + ' · ' + (p.options[a.count] ?? a.count);
    if (p.type === 'UnseenRankCount') return RANK_LABELS[p.rank] + ' ngoài tay bạn · ' + a.count + ' lá';
    if (p.type === 'OpponentCardCount') return TABLE_SEATS[p.seat].name + ' còn ' + a.count + ' lá';
  }
  if (a?.type === 'Bool') {
    const possibility = a.value ? 'Có thể' : 'Không thể';
    if (p.type === 'CanBeat') return possibility + ' chặn hoặc chặt ' + formatComboLabel(p.target);
    if (p.type === 'PairOdds') return 'Đôi ' + RANK_LABELS[p.rank] + ' khi chia ngẫu nhiên · ' +
      (a.value ? 'Trên 50%' : 'Từ 50% trở xuống');
    if (p.type === 'DeadCardQuad') return possibility + ' còn tứ quý ' + RANK_LABELS[p.rank];
    if (p.type === 'DeadCardConsecutivePairs') return possibility + ' còn ' + p.numPairs +
      ' đôi thông từ ' + RANK_LABELS[p.startRank];
  }
  return kind;
}

const SUIT_ORDER: Suit[] = [0, 1, 2, 3];

export const ForensicLab: React.FC<ForensicLabProps> = ({
  children,
  report,
  matchHistory = [], progress,
}) => {
  const [showSample, setShowSample] = useState(false);
  const [selectedHistoryId, setSelectedHistoryId] = useState<string | null>(
    null,
  );

  useEffect(() => {
    if (report) {
      setSelectedHistoryId(null);
      setShowSample(false);
    }
  }, [report]);

  const selectedHistoryRecord = useMemo(
    () =>
      selectedHistoryId
        ? matchHistory.find((m) => m.id === selectedHistoryId) ?? null
        : null,
    [selectedHistoryId, matchHistory],
  );

  const activeReport =
    selectedHistoryRecord?.report ??
    report ??
    (showSample ? SAMPLE_FORENSIC_REPORT : null);

  const events = activeReport?.eventHistory ?? [];
  const order = finishOrder(events);
  const instant = events.find(event => event.type === 'ToiTrangWon');
  const [timelineStep, setTimelineStep] = useState<number>(events.length);

  useEffect(() => {
    setTimelineStep(activeReport?.eventHistory?.length ?? 0);
  }, [activeReport]);

  const clampedStep = Math.max(0, Math.min(events.length, timelineStep));

  const timelineState = useMemo(() => {
    const playedOwner = new Map<CardId, { player: PlayerId; seq: number }>();
    for (let i = 0; i < clampedStep; i++) {
      const ev = events[i];
      if (!ev) continue;
      if (ev.type === 'ComboPlayed') {
        for (const cid of maskToCards(ev.combo.mask)) {
          playedOwner.set(cid, { player: ev.player, seq: i + 1 });
        }
      } else if (ev.type === 'ToiTrangWon') {
        for (const cid of maskToCards(ev.revealedHand)) {
          playedOwner.set(cid, { player: ev.winner, seq: i + 1 });
        }
      }
    }
    return playedOwner;
  }, [events, clampedStep]);

  const errorCardSet = useMemo(() => {
    const flagged = new Set<CardId>();
    if (!activeReport) return flagged;
    for (const audit of activeReport.probeAudits) {
      if (audit.primaryError === null) continue;
      const p = audit.probe.payload;
      if (p.type === 'OwnerAttribution') flagged.add(p.cardId);
      if (p.type === 'RelativeOrderPair') {
        flagged.add(p.cardA);
        flagged.add(p.cardB);
      }
      if (p.type === 'CardPresenceSet') {
        for (const cid of p.cards) flagged.add(cid);
      }
      if (p.type === 'MissingSuit' || p.type === 'UnseenRankCount') {
        for (const s of SUIT_ORDER) flagged.add(makeCardId(p.rank, s));
      }
    }
    return flagged;
  }, [activeReport]);

  const renderHistoryBar = () => {
    if (matchHistory.length === 0) return null;
    return (
      <section
        className="editorial-section"
        aria-label="Lịch sử ván đấu đã lưu offline"
      >
        <div className="editorial-header-row">
          <h2 className="editorial-heading">
            Lịch sử ván đấu ({matchHistory.length})
          </h2>
          <span className="editorial-meta">Lưu cục bộ</span>
        </div>
        {report && selectedHistoryRecord && <button type="button" className="btn-link"
          onClick={()=>setSelectedHistoryId(null)}>Trở về ván vừa chơi</button>}
        <div className="history-strip">
          {matchHistory.slice(0, 12).map((item, idx) => {
            const selected =
              selectedHistoryRecord?.id === item.id ||
              (!selectedHistoryRecord && report === item.report);
            return (
              <button
                key={item.id}
                type="button"
                className="history-tab"
                aria-pressed={selected}
                onClick={() => {
                  setSelectedHistoryId(item.id);
                  setShowSample(false);
                }}
              >
                #{matchHistory.length - idx} · {item.report.probeAudits.some(a => a.probe?.payload?.type === 'Tactical')
                  ? item.report.rawAccuracyPct.toFixed(1) + '%' : item.report.probeAudits.length ? 'Hạng ' + item.report.grade : 'Chưa xếp hạng'} (L
                {item.report.level} ·{' '}
                {item.roundScores[0] >= 0
                  ? `+${item.roundScores[0]}`
                  : item.roundScores[0]}
                )
              </button>
            );
          })}
        </div>
      </section>
    );
  };

  if (!activeReport) {
    return (
      <div className="workspace-container">
      {children}
        {renderHistoryBar()}
        <section className="empty-dossier">
          <span className="report-emblem" aria-hidden="true">♣</span>
          <span className="editorial-heading">Giải phẫu trí nhớ</span>
          <h1 className="dossier-title">Chưa có báo cáo ván đấu</h1>
          <p className="dossier-lead">
            Hoàn tất một ván trong Đấu Trường để xem ma trận 52 lá theo diễn biến,
            độ bền trí nhớ và sáu nhóm lỗi.
          </p>
          <div>
            <button
              type="button"
              className="btn btn--primary"
              onClick={() => {
                setShowSample(true);
                setTimelineStep(SAMPLE_FORENSIC_REPORT.eventHistory?.length ?? 0);
              }}
            >
              Xem báo cáo mẫu
            </button>
          </div>
        </section>
      </div>
    );
  }

  const { probeAudits, scoringMode, grade } = activeReport;
  const tactical = probeAudits.some(a => a.probe?.payload?.type === 'Tactical');
  const rolling = rollingRating(progress);
  const rated = probeAudits.length > 0;
  const legacy = rated && !scoringMode && activeReport !== SAMPLE_FORENSIC_REPORT;
  const compare = (score: number) => {
    const rounded = Math.round(score * 10) / 10;
    return rounded + ' (' + gradeForScore(rounded) + ')';
  };
  const timedComparison = legacy && probeAudits.every(a => a.probe?.timeoutMs > 0)
    ? compare(100 * probeAudits.reduce((sum, a) => sum + computeLatencyWeightedScore(
        a.accuracyRatio, a.responseLatencyMs, a.probe.timeoutMs, false,
      ), 0) / probeAudits.length)
    : null;

  const maxErrorCount = Math.max(1, ...activeReport.errorCounts);
  const humanHandMask = activeReport.fullDealHands?.[0] ?? 0;

  const phaseLabels = ['Early (≤14)', 'Mid (15–29)', 'Late (≥30)'];
  const lagLabels = ['Short (1–5)', 'Medium (6–14)', 'Long (15+)'];

  const decayPoints = [0, 1, 2].map((idx) => {
    const ps = activeReport.phaseScores[idx];
    const x = 44 + idx * 106;
    const score = ps ? ps.weightedScore : 0;
    const y = 88 - (score / 100) * 68;
    return { idx, x, y, ps };
  });
  const validPolyline = decayPoints
    .filter((pt) => pt.ps !== null)
    .map((pt) => `${pt.x},${pt.y}`)
    .join(' ');

  return (
    <div className="workspace-container">
      {!selectedHistoryRecord && children}
      {renderHistoryBar()}

      {!report && !selectedHistoryRecord && showSample ? (
        <div className="sample-notice" role="status">
          <span>Báo cáo mẫu</span>
          <button
            type="button"
            className="btn-link"
            onClick={() => setShowSample(false)}
          >
            Đóng mẫu
          </button>
        </div>
      ) : null}

      {order.length === 4 && (
        <ol aria-label="Thứ hạng ván đấu" className="finish-order">
          {order.map((seat, index) => (
            <li key={seat} data-human={seat === 0}>
              <span>{places[index]}</span>
              <strong>{seat === 0 ? 'Bạn' : TABLE_SEATS[seat].name}</strong>
            </li>
          ))}
        </ol>
      )}
      {instant && <p className="finish-place">
        {instant.winner === 0 ? 'Bạn' : TABLE_SEATS[instant.winner].name} tới trắng
      </p>}

      {/* Top Editorial Metrics Band (Divided by hairlines, zero card boxes) */}
      {!rated ? (
        <p className="setting-hint">Chưa đủ dữ liệu để xếp hạng trí nhớ. Ván này không có câu hỏi.</p>
      ) : tactical ? <>
        <section className="metric-band" aria-label="Kết quả chiến thuật">
          <div className="metric-item">
            <span className="metric-label">Độ chính xác ván này</span>
            <span className="metric-value mono">{activeReport.rawAccuracyPct.toFixed(1)}%</span>
          </div>
          <div className="metric-item">
            <span className="metric-label">Hạng chiến thuật hiện tại</span>
            <span className="metric-value mono">{rolling.grade
              ? rolling.grade + ' · ' + rolling.score.toFixed(1) : rolling.count + '/20 câu'}</span>
          </div>
        </section>
        <details className="setting-hint">
          <summary>Cách tính hạng sau 20 câu chiến thuật</summary>
          Tính trung bình 20 câu gần nhất theo cấp của từng câu. Hệ số từ L1 đến L5 lần lượt là
          1 · 1,3 · 1,6 · 2 · 2,5. Điểm của ván riêng lẻ không quyết định hạng.
          S+ từ 98 · S từ 92 · A từ 85 · B từ 70 · C từ 55 · D dưới 55.
        </details>
      </> : <>
      <section className="metric-band" aria-label="Tổng quan điểm trí nhớ">
        <div className="metric-item metric-item--hero">
          <span className="metric-label">Hạng trí nhớ</span>
          <span
            className="metric-value"
            style={{
              color:
                grade === 'S+' || grade === 'S' || grade === 'A'
                  ? 'var(--accent-jade)'
                  : activeReport.grade === 'D'
                    ? 'var(--accent-crimson)'
                    : 'var(--accent-brass)',
            }}
          >
            {activeReport.grade}
          </span>
        </div>
        <div className="metric-item">
          <span className="metric-label">{legacy ? 'Điểm theo cách cũ' : 'Điểm trí nhớ'}</span>
          <span className="metric-value mono">
            {activeReport.latencyWeightedScore.toFixed(1)}
          </span>
        </div>
        <div className="metric-item">
          <span className="metric-label">Độ chính xác</span>
          <span className="metric-value mono">
            {activeReport.rawAccuracyPct.toFixed(1)}%
          </span>
        </div>
        <div className="metric-item">
          <span className="metric-label">Phản hồi trung vị</span>
          <span className="metric-value mono">
            {(activeReport.medianLatencyMs / 1000).toFixed(2)} giây
          </span>
        </div>
        <div className="metric-item">
          <span className="metric-label">Cuối ván so với đầu</span>
          <span
            className="metric-value mono"
            style={{
              color:
                (activeReport.retentionDecayIndex ?? 0) < -15
                  ? 'var(--accent-crimson)'
                  : 'var(--text-primary)',
            }}
          >
            {activeReport.retentionDecayIndex !== null
              ? `${activeReport.retentionDecayIndex >= 0 ? '+' : ''}${activeReport.retentionDecayIndex.toFixed(1)}`
              : '—'}
          </span>
        </div>
      </section>

      <p className="setting-hint">
        {legacy ? <>
          Ván cũ chưa lưu chế độ giờ. Nếu chấm lại theo tiêu chí mới, Tự do được {compare(activeReport.rawAccuracyPct)}
          {timedComparison && ' · Đếm giờ được ' + timedComparison}.
        </> : scoringMode === 'UntimedPractice'
          ? 'Tự do · Điểm bằng độ chính xác. Thời gian chỉ để tham khảo.'
          : 'Đếm giờ · Mỗi câu giữ trọn điểm trong 30% thời gian đầu, sau đó giảm dần tối đa 15% phần đúng.'}
        {' '}{probeAudits.length} câu. Điểm thắng thua tính riêng.
      </p>
      <details className="setting-hint">
        <summary>Thang điểm trí nhớ hiện tại</summary>
        S+ từ 98 · S từ 92 · A từ 85 · B từ 70 · C từ 55 · D dưới 55.
        {' '}Lấy trung bình các câu. Bỏ trống được 0 điểm.
      </details>
      </>}

      {/* Two-Column Editorial Split: 6-Class Taxonomy + Retention Decay */}
      <div className="editorial-split">
        <section
          className="editorial-section"
          aria-label="Phân loại 6 lỗi trí nhớ"
        >
          <div className="editorial-header-row">
            <h2 className="editorial-heading">{tactical ? 'Sáu nhóm lỗi chiến thuật' : 'Sáu nhóm lỗi trí nhớ'}</h2>
            <span className="editorial-meta mono">Cấp {activeReport.level}</span>
          </div>

          <div className="stat-bars">
            {MEMORY_ERROR_ORDER.map((kind, idx) => {
              const count = activeReport.errorCounts[idx] ?? 0;
              const pct = (count / maxErrorCount) * 100;
              return (
                <div key={kind} className="bar-row">
                  <span>{tactical ? TACTICAL_ERRORS[idx] : ERROR_LABELS[kind].vi}</span>
                  <div className="bar-track">
                    <div
                      className={`bar-fill ${count > 0 ? 'bar-fill--crimson' : ''}`}
                      style={{ width: `${pct}%` }}
                    />
                  </div>
                  <span className="mono" style={{ textAlign: 'right' }}>
                    {count}
                  </span>
                </div>
              );
            })}
          </div>

          {!tactical && <p className="inline-meta-summary mono">
            ♦↔♥ Nhầm đỏ: {activeReport.suitConfusionBreakdown[0]} · ♠↔♣ Nhầm đen:{' '}
            {activeReport.suitConfusionBreakdown[1]} · Chéo màu:{' '}
            {activeReport.suitConfusionBreakdown[2]}
          </p>}
        </section>

        <section
          className="editorial-section"
          aria-label="Biểu đồ suy giảm trí nhớ theo pha và độ trễ"
        >
          <div className="editorial-header-row">
            <h2 className="editorial-heading">Độ bền trí nhớ</h2>
            <span className="editorial-meta">{activeReport.assistanceMode}</span>
          </div>

          <svg
            viewBox="0 0 300 108"
            className="decay-chart"
            role="img"
            aria-label="Biểu đồ điểm nhớ theo Early Mid Late"
          >
            <line
              x1="24"
              y1="20"
              x2="276"
              y2="20"
              stroke="rgba(236, 234, 227, 0.08)"
              strokeDasharray="3 3"
            />
            <line
              x1="24"
              y1="54"
              x2="276"
              y2="54"
              stroke="rgba(236, 234, 227, 0.08)"
              strokeDasharray="3 3"
            />
            <line
              x1="24"
              y1="88"
              x2="276"
              y2="88"
              stroke="rgba(236, 234, 227, 0.14)"
            />
            {validPolyline ? (
              <polyline
                fill="none"
                stroke="#c9a96a"
                strokeWidth="2"
                points={validPolyline}
              />
            ) : null}
            {decayPoints.map((pt) => (
              <g key={pt.idx}>
                {pt.ps ? (
                  <circle cx={pt.x} cy={pt.y} r="4" fill="#c9a96a" />
                ) : null}
                <text
                  x={pt.x}
                  y="103"
                  textAnchor="middle"
                  fill="#9ba8a0"
                  fontSize="10"
                  fontFamily="monospace"
                >
                  {phaseLabels[pt.idx]}
                </text>
                {pt.ps ? (
                  <text
                    x={pt.x}
                    y={Math.max(12, pt.y - 8)}
                    textAnchor="middle"
                    fill="#eceae3"
                    fontSize="10"
                    fontFamily="monospace"
                  >
                    {pt.ps.weightedScore.toFixed(0)}
                  </text>
                ) : null}
              </g>
            ))}
          </svg>

          <div className="stat-bars">
            {lagLabels.map((lbl, idx) => {
              const acc = activeReport.lagAccuracy[idx];
              return (
                <div key={lbl} className="bar-row">
                  <span>Lag {lbl}</span>
                  <div className="bar-track">
                    <div
                      className="bar-fill bar-fill--jade"
                      style={{ width: `${acc ?? 0}%` }}
                    />
                  </div>
                  <span className="mono" style={{ textAlign: 'right' }}>
                    {acc !== null && acc !== undefined
                      ? `${acc.toFixed(0)}%`
                      : '—'}
                  </span>
                </div>
              );
            })}
          </div>
        </section>
      </div>

      {/* Interactive 52-Card Matrix (Calm Borderless Heatmap) */}
      <section
        className="editorial-section"
        aria-label="Ma trận giải phẫu 52 lá bài"
      >
        <div className="editorial-header-row">
          <h2 className="editorial-heading">Ma trận 52 lá theo diễn biến</h2>
          <div className="timeline-control">
            <label htmlFor="forensic-timeline" className="editorial-meta mono">
              Nước {clampedStep}/{events.length}
            </label>
            <input
              id="forensic-timeline"
              type="range"
              className="brass-range"
              min={0}
              max={events.length}
              value={clampedStep}
              onChange={(e) => setTimelineStep(Number(e.target.value))}
            />
          </div>
        </div>

        <div className="matrix-table" data-testid="forensic-52-matrix">
          <div />
          {RANK_LABELS.map((rLabel) => (
            <div key={rLabel} className="matrix-header-cell">
              {rLabel}
            </div>
          ))}

          {SUIT_ORDER.map((suit) => (
            <React.Fragment key={suit}>
              <div
                className="matrix-suit-cell"
                style={{
                  color:
                    suit >= 2
                      ? 'var(--accent-crimson-ink)'
                      : 'var(--text-primary)',
                }}
              >
                {SUIT_SYMBOLS[suit]}
              </div>
              {RANK_LABELS.map((_, rIdx) => {
                const rank = rIdx as Rank;
                const cid = makeCardId(rank, suit);
                const played = timelineState.get(cid);
                const inHuman = maskHasCard(humanHandMask, cid);
                const flagged = errorCardSet.has(cid);

                let stateClass = 'matrix-card-cell--unseen';
                let subText = '·';
                if (played) {
                  stateClass = 'matrix-card-cell--played';
                  subText = `G${played.player}#${played.seq}`;
                } else if (inHuman) {
                  stateClass = 'matrix-card-cell--human';
                  subText = 'BẠN';
                }

                return (
                  <div
                    key={cid}
                    className={`matrix-card-cell ${stateClass} ${
                      flagged ? 'matrix-card-cell--flagged' : ''
                    }`}
                    title={`${formatCardLabel(cid)} · ${
                      played
                        ? `${TABLE_SEATS[played.player].name} đánh tại bước #${played.seq}`
                        : inHuman
                          ? 'Trong tay bạn'
                          : 'Chưa đánh tại mốc này'
                    }`}
                  >
                    <span
                      style={{
                        color:
                          suit >= 2 && !inHuman
                            ? 'var(--accent-crimson-ink)'
                            : undefined,
                        fontWeight: 600,
                      }}
                    >
                      {formatCardLabel(cid)}
                    </span>
                    <span className="matrix-card-sub">{subText}</span>
                  </div>
                );
              })}
            </React.Fragment>
          ))}
        </div>
      </section>

      {/* Blindness Notes & Probe Breakdown (Open Hairline Lists) */}
      <div className="editorial-split">
        {!tactical && <section className="editorial-section" aria-label="Điểm mù chiến thuật">
          <div className="editorial-header-row">
            <h2 className="editorial-heading">Điểm mù chiến thuật</h2>
            <span className="editorial-meta mono">
              {activeReport.tacticalBlindnessNotes.length}
            </span>
          </div>
          {activeReport.tacticalBlindnessNotes.length === 0 ? (
            <p className="setting-hint">
              Không phát hiện điểm mù chiến thuật đáng kể.
            </p>
          ) : (
            <ul className="editorial-list">
              {activeReport.tacticalBlindnessNotes.map((note, idx) => (
                <li key={idx} className="editorial-list__row">
                  <span className="dot dot--crimson" aria-hidden="true" />
                  <span className="mono editorial-meta">
                    #{note.eventSeq} {note.relatedError}
                  </span>
                  <span>{note.summary}</span>
                </li>
              ))}
            </ul>
          )}
        </section>}

        <section className="editorial-section" aria-label="Nhật ký từng Probe">
          <div className="editorial-header-row">
            <h2 className="editorial-heading">Đáp án từng câu</h2>
            <span className="editorial-meta mono">
              {activeReport.probeAudits.length} lượt
            </span>
          </div>
          <div className="editorial-list">
            {activeReport.probeAudits.map((audit) => (
              <div key={audit.probe.probeId} className="probe-audit-row">
                <div className="probe-audit-row__main">
                  <span
                    className={`dot ${
                      audit.primaryError ? 'dot--crimson' : 'dot--jade'
                    }`}
                    aria-hidden="true"
                  />
                  <span className="mono">
                    {audit.accuracyRatio === 1 ? 'Đúng' : audit.accuracyRatio > 0 ? (tactical ? 'Chấp nhận được' : 'Đúng một phần') : 'Sai'}
                  </span>
                  <span className="editorial-meta">{recallResult(audit.probe)}</span>
                </div>
                <span className="editorial-meta mono">
                  {audit.responseLatencyMs}ms ·{' '}
                  {(audit.weightedScore * 100).toFixed(0)}đ
                </span>
              </div>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
};
