import React, { useEffect, useMemo, useState } from 'react';
import {
  CardId,
  MatchForensicReport,
  MEMORY_ERROR_ORDER,
  MemoryErrorKind,
  PlayerId,
  Rank,
  Suit,
  TABLE_SEATS,
} from '../types/protocol.ts';
import {
  formatCardLabel,
  makeCardId,
  maskHasCard,
  maskToCards,
  RANK_LABELS,
  SUIT_SYMBOLS,
} from '../utils/cards.ts';
import { SAMPLE_FORENSIC_REPORT } from '../utils/sampleData.ts';
import { StoredMatchRecord } from '../utils/storage.ts';

export interface ForensicLabProps {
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

const SUIT_ORDER: Suit[] = [0, 1, 2, 3];

export const ForensicLab: React.FC<ForensicLabProps> = ({
  report,
  matchHistory = [],
}) => {
  const [showSample, setShowSample] = useState(false);
  const [selectedHistoryId, setSelectedHistoryId] = useState<string | null>(null);

  // Reset history override when a newer live report finishes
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
      <section className="panel" aria-label="Lịch sử ván đấu đã lưu offline">
        <div className="panel-header">
          <h2 className="panel-title">Offline Match History ({matchHistory.length})</h2>
          <span className="pill mono">IndexedDB + Local</span>
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          {matchHistory.slice(0, 12).map((item, idx) => {
            const selected =
              selectedHistoryRecord?.id === item.id ||
              (!selectedHistoryRecord && report === item.report);
            return (
              <button
                key={item.id}
                type="button"
                className={`btn btn--sm ${selected ? 'btn--primary' : ''}`}
                aria-pressed={selected}
                onClick={() => {
                  setSelectedHistoryId(item.id);
                  setShowSample(false);
                }}
              >
                #{matchHistory.length - idx} · Hạng {item.report.grade} (L
                {item.report.level} · {item.roundScores[0] >= 0 ? `+${item.roundScores[0]}` : item.roundScores[0]})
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
        {renderHistoryBar()}
        <div className="panel" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div className="panel-header">
            <h2 className="panel-title">Post-Match Forensic Lab</h2>
            <span className="pill">Chưa có dữ liệu ván vừa kết thúc</span>
          </div>
          <p style={{ margin: 0, color: 'var(--text-secondary)' }}>
            Hoàn thành một ván đấu trong Arena để giải mã ma trận 52 lá, biểu đồ suy giảm trí nhớ
            theo pha (Early/Mid/Late), và 6 nhóm sai số trí nhớ.
          </p>
          <div>
            <button
              type="button"
              className="btn btn--primary btn--sm"
              onClick={() => {
                setShowSample(true);
                setTimelineStep(SAMPLE_FORENSIC_REPORT.eventHistory?.length ?? 0);
              }}
            >
              Xem báo cáo mẫu (Sample Audit)
            </button>
          </div>
        </div>
      </div>
    );
  }

  const maxErrorCount = Math.max(1, ...activeReport.errorCounts);
  const humanHandMask = activeReport.fullDealHands?.[0] ?? 0;

  const phaseLabels = ['Early (≤14)', 'Mid (15–29)', 'Late (≥30)'];
  const lagLabels = ['Short (1–5)', 'Medium (6–14)', 'Long (15+)'];

  const decayPoints = [0, 1, 2].map((idx) => {
    const ps = activeReport.phaseScores[idx];
    const x = 40 + idx * 110;
    const score = ps ? ps.weightedScore : 0;
    const y = 92 - (score / 100) * 76;
    return { idx, x, y, ps };
  });
  const validPolyline = decayPoints
    .filter((pt) => pt.ps !== null)
    .map((pt) => `${pt.x},${pt.y}`)
    .join(' ');

  return (
    <div className="workspace-container">
      {renderHistoryBar()}

      {!report && !selectedHistoryRecord && showSample ? (
        <div className="wasm-banner" role="status">
          <span>
            <strong>SAMPLE AUDIT DATA:</strong> Đang hiển thị báo cáo minh họa cấu trúc Forensic
            Lab (chưa phải dữ liệu trận thực tế).
          </span>
          <button
            type="button"
            className="btn btn--ghost btn--sm"
            onClick={() => setShowSample(false)}
          >
            Đóng mẫu
          </button>
        </div>
      ) : null}

      {/* Top KPI Strip */}
      <div className="kpi-grid">
        <div className="kpi-card">
          <div className="kpi-card__label">Hạng Trí Nhớ</div>
          <div
            className="kpi-card__value"
            style={{
              color:
                activeReport.grade === 'S' || activeReport.grade === 'A'
                  ? 'var(--accent-emerald)'
                  : activeReport.grade === 'D'
                    ? 'var(--accent-crimson)'
                    : 'var(--accent-gold)',
            }}
          >
            {activeReport.grade}
          </div>
        </div>
        <div className="kpi-card">
          <div className="kpi-card__label">Điểm Trọng Số Tốc Độ</div>
          <div className="kpi-card__value">
            {activeReport.latencyWeightedScore.toFixed(1)}
          </div>
        </div>
        <div className="kpi-card">
          <div className="kpi-card__label">Độ Chính Xác Gốc</div>
          <div className="kpi-card__value">
            {activeReport.rawAccuracyPct.toFixed(1)}%
          </div>
        </div>
        <div className="kpi-card">
          <div className="kpi-card__label">Trung Vị Phản Hồi</div>
          <div className="kpi-card__value">
            {activeReport.medianLatencyMs} ms
          </div>
        </div>
        <div className="kpi-card">
          <div className="kpi-card__label">Độ Dốc Suy Giảm (Late-Early)</div>
          <div
            className="kpi-card__value"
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
          </div>
        </div>
      </div>

      {/* Error Taxonomy + Retention Decay Charts */}
      <div className="two-col-grid">
        <section className="panel" aria-label="Phân loại 6 lỗi trí nhớ">
          <div className="panel-header">
            <h2 className="panel-title">6-Class Memory Error Taxonomy</h2>
            <span className="pill mono">L{activeReport.level}</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            {MEMORY_ERROR_ORDER.map((kind, idx) => {
              const count = activeReport.errorCounts[idx] ?? 0;
              const pct = (count / maxErrorCount) * 100;
              return (
                <div key={kind} className="bar-row">
                  <span>{ERROR_LABELS[kind].vi}</span>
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
          <div
            style={{
              marginTop: 14,
              paddingTop: 10,
              borderTop: '1px solid var(--border-hairline)',
              display: 'flex',
              gap: 8,
              flexWrap: 'wrap',
            }}
          >
            <span className="pill mono">
              ♦↔♥ Red Swap: {activeReport.suitConfusionBreakdown[0]}
            </span>
            <span className="pill mono">
              ♠↔♣ Black Swap: {activeReport.suitConfusionBreakdown[1]}
            </span>
            <span className="pill mono">
              Cross-Color: {activeReport.suitConfusionBreakdown[2]}
            </span>
          </div>
        </section>

        <section className="panel" aria-label="Biểu đồ suy giảm trí nhớ theo pha và độ trễ">
          <div className="panel-header">
            <h2 className="panel-title">Retention Decay & Exposure Lag</h2>
            <span className="pill mono">{activeReport.assistanceMode}</span>
          </div>

          <svg
            viewBox="0 0 300 112"
            style={{ width: '100%', height: 112, display: 'block', marginBottom: 12 }}
            role="img"
            aria-label="Biểu đồ điểm nhớ theo Early Mid Late"
          >
            <line x1="24" y1="16" x2="280" y2="16" stroke="#242C36" strokeDasharray="3 3" />
            <line x1="24" y1="54" x2="280" y2="54" stroke="#242C36" strokeDasharray="3 3" />
            <line x1="24" y1="92" x2="280" y2="92" stroke="#242C36" />
            {validPolyline ? (
              <polyline
                fill="none"
                stroke="#E5A93C"
                strokeWidth="2.5"
                points={validPolyline}
              />
            ) : null}
            {decayPoints.map((pt) => (
              <g key={pt.idx}>
                {pt.ps ? (
                  <circle cx={pt.x} cy={pt.y} r="4.5" fill="#E5A93C" />
                ) : null}
                <text
                  x={pt.x}
                  y="107"
                  textAnchor="middle"
                  fill="#98A4B3"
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
                    fill="#EDF1F5"
                    fontSize="10"
                    fontFamily="monospace"
                  >
                    {pt.ps.weightedScore.toFixed(0)}
                  </text>
                ) : null}
              </g>
            ))}
          </svg>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {lagLabels.map((lbl, idx) => {
              const acc = activeReport.lagAccuracy[idx];
              return (
                <div key={lbl} className="bar-row">
                  <span>Lag {lbl}</span>
                  <div className="bar-track">
                    <div
                      className="bar-fill bar-fill--emerald"
                      style={{ width: `${acc ?? 0}%` }}
                    />
                  </div>
                  <span className="mono" style={{ textAlign: 'right' }}>
                    {acc !== null && acc !== undefined ? `${acc.toFixed(0)}%` : '—'}
                  </span>
                </div>
              );
            })}
          </div>
        </section>
      </div>

      {/* Interactive 52-Card Forensic Matrix + Timeline Scrubber */}
      <section className="panel" aria-label="Ma trận giải phẫu 52 lá bài">
        <div className="panel-header">
          <h2 className="panel-title">52-Card Forensic Matrix</h2>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
            <label htmlFor="forensic-timeline" className="mono" style={{ fontSize: 12 }}>
              Event Step: {clampedStep}/{events.length}
            </label>
            <input
              id="forensic-timeline"
              type="range"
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
                  color: suit >= 2 ? 'var(--accent-crimson)' : 'var(--text-primary)',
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
                let subText = '—';
                if (played) {
                  stateClass = 'matrix-card-cell--played';
                  subText = `S${played.player}#${played.seq}`;
                } else if (inHuman) {
                  stateClass = 'matrix-card-cell--human';
                  subText = 'YOU';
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
                          suit >= 2 && !inHuman ? 'var(--accent-crimson)' : undefined,
                        fontWeight: 700,
                      }}
                    >
                      {formatCardLabel(cid)}
                    </span>
                    <span>{subText}</span>
                  </div>
                );
              })}
            </React.Fragment>
          ))}
        </div>
      </section>

      {/* Tactical Blindness Notes & Probe Audits */}
      <div className="two-col-grid">
        <section className="panel" aria-label="Điểm mù chiến thuật">
          <div className="panel-header">
            <h2 className="panel-title">Tactical Blindness Notes</h2>
            <span className="pill">{activeReport.tacticalBlindnessNotes.length}</span>
          </div>
          {activeReport.tacticalBlindnessNotes.length === 0 ? (
            <p style={{ margin: 0, color: 'var(--text-secondary)' }}>
              Không phát hiện điểm mù chiến thuật nghiêm trọng.
            </p>
          ) : (
            <ul style={{ margin: 0, paddingLeft: 18, display: 'flex', flexDirection: 'column', gap: 8 }}>
              {activeReport.tacticalBlindnessNotes.map((note, idx) => (
                <li key={idx}>
                  <span className="pill pill--crimson mono" style={{ marginRight: 8 }}>
                    #{note.eventSeq} · {note.relatedError}
                  </span>
                  <span>{note.summary}</span>
                </li>
              ))}
            </ul>
          )}
        </section>

        <section className="panel" aria-label="Nhật ký từng Probe">
          <div className="panel-header">
            <h2 className="panel-title">Probe Audit Breakdown</h2>
            <span className="pill mono">{activeReport.probeAudits.length} probes</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {activeReport.probeAudits.map((audit) => (
              <div
                key={audit.probe.probeId}
                style={{
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  gap: 8,
                  padding: '6px 10px',
                  borderRadius: 'var(--radius-sm)',
                  backgroundColor: 'var(--bg-canvas)',
                  border: '1px solid var(--border-hairline)',
                  flexWrap: 'wrap',
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                  <span
                    className={`pill mono ${
                      audit.primaryError ? 'pill--crimson' : 'pill--emerald'
                    }`}
                  >
                    {audit.primaryError ?? 'VERIFIED'}
                  </span>
                  <span className="mono">{audit.probe.kind}</span>
                </div>
                <span className="mono" style={{ color: 'var(--text-secondary)' }}>
                  {audit.responseLatencyMs}ms · {(audit.weightedScore * 100).toFixed(0)}pt
                </span>
              </div>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
};
