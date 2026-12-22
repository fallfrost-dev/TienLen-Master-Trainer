import {TACTICAL_ERRORS, rollingRating} from '../utils/tactical.ts';
import React, { useRef, useState } from 'react';
import { OfflinePwaStatus } from '../pwa/registerSw.ts';
import {
  AI_BUDGET_MS,
  AiBudgetPreset,
  AssistanceMode,
  DrillArchetype,
  LEVEL_FOCUS_SPECS,
  MemoryErrorKind,
  MemoryLevel,
  ProbeCadence,
  RuleConfig,
  TimerPolicy,
  UserMemoryProfile,
} from '../types/protocol.ts';
import { MobileHandLayout, StoredMatchRecord } from '../utils/storage.ts';
import { DeviceBenchmarkReport } from '../workers/useEngineBridge.ts';

export interface DrillsAndRulesPanelProps {
  children?: React.ReactNode;
  viewMode?: 'drills' | 'all';
  memoryLevel: MemoryLevel;
  assistanceMode: AssistanceMode;
  cadence: ProbeCadence;
  timerPolicy: TimerPolicy;
  strictBlindProbeHand: boolean;
  ruleConfig: RuleConfig;
  aiBudget: AiBudgetPreset;
  profile: UserMemoryProfile;
  wasmReady: boolean;
  mobileHandLayout?: MobileHandLayout;
  batterySaver?: boolean;
  matchHistory?: StoredMatchRecord[];
  pwaStatus?: OfflinePwaStatus;
  storagePersisted?: boolean | null;
  benchmarkRunning?: boolean;
  benchmarkReport?: DeviceBenchmarkReport | null;
  onOpenSettings?: () => void;
  onChangeMemoryLevel: (level: MemoryLevel) => void;
  onChangeAssistanceMode: (mode: AssistanceMode) => void;
  onChangeCadence: (cadence: ProbeCadence) => void;
  onChangeTimerPolicy: (policy: TimerPolicy) => void;
  onChangeStrictBlindHand: (strict: boolean) => void;
  onChangeRuleConfig: (next: RuleConfig) => void;
  onChangeAiBudget: (budget: AiBudgetPreset) => void;
  onChangeMobileHandLayout?: (layout: MobileHandLayout) => void;
  onChangeBatterySaver?: (enabled: boolean) => void;
  onExportBackup?: () => Promise<string> | string;
  onImportBackup?: (jsonText: string) => Promise<{ ok: boolean; message: string }>;
  onResetProgress?: () => Promise<void>;
  onRunBenchmark?: (budget: AiBudgetPreset) => Promise<void>;
  onLaunchDrill: (archetype: DrillArchetype) => void;
}

const DRILL_INFO: Record<
  DrillArchetype,
  { title: string; targetError: MemoryErrorKind; description: string }
> = {
  PigWarfare: {
    title: 'Pig Warfare (Quên Heo)',
    targetError: 'MissedPig',
    description: 'Đếm heo ngoài tay và cân nhắc nguy cơ bị chặt.',
  },
  SuitMirrorClash: {
    title: 'Suit Mirror Clash (Nhầm chất)',
    targetError: 'SuitConfusion',
    description: 'Tách các cặp đồng màu (♦/♥, ♠/♣) ở nhóm 9..2 giữa các đối thủ.',
  },
  OwnerCrossfire: {
    title: 'Owner Crossfire (Nhầm người đánh)',
    targetError: 'OwnerAttributionError',
    description: 'Bật Ghi nhớ chính xác 52 lá để luyện nhớ ai đã đánh bài cao.',
  },
  MidRankStraightStorm: {
    title: 'Mid-Rank Straight Storm',
    targetError: 'PhantomCardRecall',
    description: 'Mật độ sảnh trung 7..A cao buộc trừ lá chết nhanh và chuẩn.',
  },
  PassTrapDiscipline: {
    title: 'Pass Trap Discipline',
    targetError: 'PassInferenceBlindness',
    description: 'Thế bài kiểm soát bất đối xứng tạo nhiều nhịp Pass để bắt trần.',
  },
  EnduranceSequence: {
    title: 'Endurance Sequence (L5)',
    targetError: 'OrderSequenceError',
    description: 'Bật Ghi nhớ chính xác 52 lá để luyện thứ tự đánh trong ván dài.',
  },
};

export const DrillsAndRulesPanel: React.FC<DrillsAndRulesPanelProps> = ({
  children,
  viewMode = 'all',
  memoryLevel,
  assistanceMode,
  cadence,
  timerPolicy,
  strictBlindProbeHand,
  ruleConfig,
  aiBudget,
  profile,
  wasmReady,
  benchmarkRunning = false,
  benchmarkReport = null,
  onOpenSettings,
  onChangeMemoryLevel,
  onChangeAssistanceMode,
  onChangeCadence,
  onChangeTimerPolicy,
  onChangeStrictBlindHand,
  onChangeRuleConfig,
  onChangeAiBudget,
  onExportBackup,
  onImportBackup,
  onResetProgress,
  onRunBenchmark,
  onLaunchDrill,
}) => {
  const rating = rollingRating(profile.tactical);
  const rates = TACTICAL_ERRORS.map((_, index) => {
    const attempts = profile.tactical?.attempts[index] ?? 0;
    return attempts ? (profile.tactical?.errors[index] ?? 0) / attempts : null;
  });
  const worst = rates.indexOf(Math.max(0, ...rates.map(rate => rate ?? 0)));
  const focus = (rates[worst] ?? 0) > 0 ? ([1, 3, 2, 4, 4, 5] as MemoryLevel[])[worst] : undefined;

  const [backupText, setBackupText] = useState('');
  const [backupStatus, setBackupStatus] = useState<string | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const toggleRule = (key: keyof Omit<RuleConfig, 'gameMode' | 'penalties'>) => {
    onChangeRuleConfig({
      ...ruleConfig,
      [key]: !ruleConfig[key],
    });
  };

  const handleFileChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file || !onImportBackup) return;
    const text = await file.text();
    const res = await onImportBackup(text);
    setBackupStatus(res.message);
    e.target.value = '';
  };

  return (
    <div className="workspace-container">
      {children}
      {/* Top Focus Header */}
      <section className="editorial-section" aria-label="Chọn 5 cấp độ trí nhớ">
        <div className="editorial-header-row">
          <div>
            <h2 className="editorial-heading">Luyện trí nhớ</h2>
            <p className="setting-hint" style={{ marginTop: 4 }}>
              Hạng chiến thuật · {rating.grade ? rating.grade + ' (' + rating.score.toFixed(1) + '/100)'
                : rating.count + '/20 câu để xếp hạng'}. Master AI giữ nguyên sức mạnh.
            </p>
          </div>

          {onOpenSettings ? (
            <button
              type="button"
              className="btn-link"
              onClick={onOpenSettings}
            >
              Cấu hình
            </button>
          ) : (
            <span className="editorial-meta">
              Master AI: 100% Locked (Zero Nerf)
            </span>
          )}
        </div>

        {/* Hairline Level Stack (Zero nested boxes or badges) */}
        <div className="level-list">
          {([1, 2, 3, 4, 5] as MemoryLevel[]).map((lvl) => {
            const spec = LEVEL_FOCUS_SPECS[lvl];
            const stats = profile.levelMastery[lvl - 1];
            const selected = memoryLevel === lvl;
            return (
              <button
                key={lvl}
                type="button"
                className="level-row"
                aria-pressed={selected}
                onClick={() => onChangeMemoryLevel(lvl)}
              >
                <span className="level-index" aria-hidden="true">{String(lvl).padStart(2, '0')}</span>
                <div className="level-row__copy">
                  <strong className="level-row__title">{spec.title}</strong>
                  <span className="level-row__sub">{spec.subtitle}</span>
                </div>
                <div className="level-row__stats mono">
                  <span>{spec.difficultyWeight}x</span>
                  <span className="meta-dot" aria-hidden="true">·</span>
                  <span>{stats?.combatRounds ?? 0} ván</span>
                  <span className="meta-dot" aria-hidden="true">·</span>
                  <span>
                    {stats && stats.combatProbes > 0
                      ? `${stats.rollingWeightedScore.toFixed(1)}%`
                      : '—'}
                  </span>
                </div>
              </button>
            );
          })}
        </div>
      </section>

      {/* Priority Recommendation + 6 Targeted Drills + EMA Profile */}
      <div className="editorial-split">
        <section
          className="editorial-section"
          aria-label="Hồ sơ điểm yếu và bài tập chuyên biệt"
        >
          <div className="editorial-header-row">
            <h2 className="editorial-heading">Lỗi thường gặp</h2>
            <span className="editorial-meta mono">
              {profile.totalMatches} trận
            </span>
          </div>

          <div className="stat-bars">
            {TACTICAL_ERRORS.map((kind, idx) => {
              const ema = rates[idx] ?? 0;
              const pct = Math.min(100, Math.round(ema * 100));
              const isTarget = idx === worst && ema > 0;
              return (
                <div key={kind} className="bar-row">
                  <span
                    style={{
                      color: isTarget ? 'var(--accent-brass)' : undefined,
                      fontWeight: isTarget ? 600 : 400,
                    }}
                  >
                    {kind}
                  </span>
                  <div className="bar-track">
                    <div
                      className={`bar-fill ${pct > 30 ? 'bar-fill--crimson' : ''}`}
                      style={{ width: `${pct}%` }}
                    />
                  </div>
                  <span className="mono" style={{ textAlign: 'right' }}>
                    {rates[idx] == null ? '—' : pct + '%'}
                  </span>
                </div>
              );
            })}
          </div>

          {focus && <div className="recommended-drill">
            <div>
              <span className="editorial-heading" style={{ color: 'var(--accent-brass)' }}>
                Ưu tiên khắc phục
              </span>
              <strong className="recommended-drill__title">{TACTICAL_ERRORS[worst]}</strong>
              <span className="setting-hint">{LEVEL_FOCUS_SPECS[focus].subtitle}</span>
            </div>
            <button
              type="button"
              className="btn btn--primary"
              disabled={!wasmReady}
              onClick={() => onChangeMemoryLevel(focus)}
            >
              Chọn L{focus}
            </button>
          </div>}
        </section>

        <section className="editorial-section" aria-label="Bài tập mục tiêu">
          <div className="editorial-header-row">
            <h2 className="editorial-heading">Bài tập tình huống</h2>
            <span className="editorial-meta">6 bài tập</span>
          </div>

          <div className="drill-list">
            {(Object.keys(DRILL_INFO) as DrillArchetype[]).map((arch) => {
              const info = DRILL_INFO[arch];
              return (
                <button
                  key={arch}
                  type="button"
                  className="drill-row"
                  disabled={!wasmReady}
                  onClick={() => onLaunchDrill(arch)}
                >
                  <div className="drill-row__copy">
                    <strong>{info.title}</strong>
                    <span>{info.description}</span>
                  </div>
                  <span className="drill-row__cta">Luyện →</span>
                </button>
              );
            })}
          </div>
        </section>
      </div>

      {/* Standalone Compatibility Section when rendered outside App Settings Drawer */}
      {viewMode === 'all' ? (
        <section className="editorial-section" aria-label="Cấu hình & Hệ thống">
          <div className="editorial-header-row">
            <h2 className="editorial-heading">Cấu hình nhanh & Hệ thống</h2>
            <span className="editorial-meta mono">
              {assistanceMode} · {AI_BUDGET_MS[aiBudget]}ms
            </span>
          </div>

          <div className="settings-inline-compat">
            <div className="setting-row">
              <span className="setting-label">Môi trường hỗ trợ</span>
              <div className="segmented-control segmented-control--inline">
                {(
                  ['CombatStandard', 'CombatProBlind', 'DrillFocused'] as AssistanceMode[]
                ).map((m) => (
                  <button
                    key={m}
                    type="button"
                    className="segmented-btn"
                    aria-pressed={assistanceMode === m}
                    onClick={() => onChangeAssistanceMode(m)}
                  >
                    {m}
                  </button>
                ))}
              </div>
            </div>

            <div className="setting-row">
              <span className="setting-label">Cadence & Đồng hồ</span>
              <div className="segmented-control segmented-control--inline">
                {(['Light', 'Standard', 'Intensive'] as ProbeCadence[]).map((c) => (
                  <button
                    key={c}
                    type="button"
                    className="segmented-btn"
                    aria-pressed={cadence === c}
                    onClick={() => onChangeCadence(c)}
                  >
                    {c}
                  </button>
                ))}
                <button
                  type="button"
                  className="segmented-btn"
                  aria-pressed={timerPolicy.type === 'UntimedPractice'}
                  onClick={() =>
                    onChangeTimerPolicy(
                      timerPolicy.type === 'StrictTimed'
                        ? { type: 'UntimedPractice' }
                        : { type: 'StrictTimed', autoSubmitOnExpire: true },
                    )
                  }
                >
                  {timerPolicy.type === 'StrictTimed' ? 'Strict Timed' : 'Untimed'}
                </button>
              </div>
            </div>

            {assistanceMode === 'CombatProBlind' ? (
              <label className="setting-row setting-row--switch">
                <span className="setting-label">Che bài trên tay khi Probe</span>
                <input
                  type="checkbox"
                  className="ios-switch"
                  checked={strictBlindProbeHand}
                  onChange={(e) => onChangeStrictBlindHand(e.target.checked)}
                />
              </label>
            ) : null}

            <label className="setting-row setting-row--switch">
              <span className="setting-label">Bắt buộc đánh 3♠ ở ván đầu</span>
              <input
                type="checkbox"
                className="ios-switch"
                checked={ruleConfig.mustPlay3SpadesFirstGame}
                onChange={() => toggleRule('mustPlay3SpadesFirstGame')}
              />
            </label>

            <div className="setting-row">
              <span className="setting-label">
                Master AI Budget ({AI_BUDGET_MS[aiBudget]} ms)
              </span>
              <div className="segmented-control segmented-control--inline">
                {(['Fast150', 'Master450', 'Deep1000'] as AiBudgetPreset[]).map(
                  (preset) => (
                    <button
                      key={preset}
                      type="button"
                      className="segmented-btn"
                      aria-pressed={aiBudget === preset}
                      onClick={() => onChangeAiBudget(preset)}
                    >
                      {AI_BUDGET_MS[preset]}ms
                    </button>
                  ),
                )}
              </div>
            </div>

            <div className="setting-row">
              <span className="setting-label">Benchmark WASM AI</span>
              <button
                type="button"
                className="btn btn--secondary btn--sm"
                disabled={!wasmReady || benchmarkRunning || !onRunBenchmark}
                onClick={() => onRunBenchmark?.(aiBudget)}
              >
                {benchmarkRunning
                  ? 'Đang đo WASM AI…'
                  : `Chạy Benchmark (${AI_BUDGET_MS[aiBudget]}ms)`}
              </button>
            </div>

            {benchmarkReport ? (
              <div className="benchmark-summary mono">
                Mean {benchmarkReport.meanElapsedMs}ms · Max{' '}
                {benchmarkReport.maxElapsedMs}ms · Avg{' '}
                {benchmarkReport.meanIterations} iters
              </div>
            ) : null}

            {onExportBackup && onImportBackup && onResetProgress ? (
              <div className="backup-actions" style={{ marginTop: 8 }}>
                <button
                  type="button"
                  className="btn btn--secondary btn--sm"
                  onClick={async () => {
                    const j = await onExportBackup();
                    setBackupText(j);
                  }}
                >
                  Xuất JSON
                </button>
                <button
                  type="button"
                  className="btn btn--secondary btn--sm"
                  onClick={() => fileInputRef.current?.click()}
                >
                  Nhập tệp
                </button>
                <input
                  ref={fileInputRef}
                  type="file"
                  accept=".json,application/json"
                  style={{ display: 'none' }}
                  onChange={handleFileChange}
                />
                {backupText ? (
                  <span className="editorial-meta">{backupText.length} bytes</span>
                ) : null}
                {backupStatus ? (
                  <span className="editorial-meta">{backupStatus}</span>
                ) : null}
              </div>
            ) : null}
          </div>
        </section>
      ) : null}
    </div>
  );
};
