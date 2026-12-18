import React, { useRef, useState } from 'react';
import { OfflinePwaStatus } from '../pwa/registerSw.ts';
import {
  AI_BUDGET_MS,
  AiBudgetPreset,
  AssistanceMode,
  DrillArchetype,
  LEVEL_FOCUS_SPECS,
  MEMORY_ERROR_ORDER,
  MemoryErrorKind,
  MemoryLevel,
  ProbeCadence,
  RuleConfig,
  selectRecommendedDrill,
  TimerPolicy,
  UserMemoryProfile,
} from '../types/protocol.ts';
import { MobileHandLayout, StoredMatchRecord } from '../utils/storage.ts';
import { DeviceBenchmarkReport } from '../workers/useEngineBridge.ts';

export interface DrillsAndRulesPanelProps {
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
    description: 'Chia đều 4 Heo + có Hàng cắt ép ghi nhớ từng chất 2♠♣♦♥.',
  },
  SuitMirrorClash: {
    title: 'Suit Mirror Clash (Nhầm chất)',
    targetError: 'SuitConfusion',
    description: 'Phân tách các cặp cùng màu (♦/♥, ♠/♣) ở hàng 9..2 giữa các đối thủ.',
  },
  OwnerCrossfire: {
    title: 'Owner Crossfire (Nhầm người đánh)',
    targetError: 'OwnerAttributionError',
    description: 'Phân bổ đều bài cao J..2 vào đúng ghế đối thủ hay bị nhớ nhầm.',
  },
  MidRankStraightStorm: {
    title: 'Mid-Rank Straight Storm',
    targetError: 'PhantomCardRecall',
    description: 'Mật độ sảnh trung 7..A dày đặc buộc trừ lá chết nhanh và chính xác.',
  },
  PassTrapDiscipline: {
    title: 'Pass Trap Discipline',
    targetError: 'PassInferenceBlindness',
    description: 'Thế bài kiểm soát bất đối xứng tạo nhiều sóng Pass để bắt trần bài.',
  },
  EnduranceSequence: {
    title: 'Endurance Sequence (L5)',
    targetError: 'OrderSequenceError',
    description: 'Ván đấu kéo dài 8+ vòng với cadence dày kiểm tra thứ tự Late-game.',
  },
};

export const DrillsAndRulesPanel: React.FC<DrillsAndRulesPanelProps> = ({
  memoryLevel,
  assistanceMode,
  cadence,
  timerPolicy,
  strictBlindProbeHand,
  ruleConfig,
  aiBudget,
  profile,
  wasmReady,
  mobileHandLayout = 'fan',
  batterySaver = false,
  matchHistory = [],
  pwaStatus,
  storagePersisted = null,
  benchmarkRunning = false,
  benchmarkReport = null,
  onChangeMemoryLevel,
  onChangeAssistanceMode,
  onChangeCadence,
  onChangeTimerPolicy,
  onChangeStrictBlindHand,
  onChangeRuleConfig,
  onChangeAiBudget,
  onChangeMobileHandLayout,
  onChangeBatterySaver,
  onExportBackup,
  onImportBackup,
  onResetProgress,
  onRunBenchmark,
  onLaunchDrill,
}) => {
  const recommended = selectRecommendedDrill(profile);
  const recInfo = DRILL_INFO[recommended.archetype];

  const [backupText, setBackupText] = useState('');
  const [backupStatus, setBackupStatus] = useState<string | null>(null);
  const [confirmReset, setConfirmReset] = useState(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const toggleRule = (key: keyof Omit<RuleConfig, 'gameMode' | 'penalties'>) => {
    onChangeRuleConfig({
      ...ruleConfig,
      [key]: !ruleConfig[key],
    });
  };

  const handleExportClick = async () => {
    if (!onExportBackup) return;
    const json = await onExportBackup();
    setBackupText(json);
    const fileName = `tienlen-master-backup-${new Date().toISOString().slice(0, 10)}.json`;
    try {
      const blob = new Blob([json], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = fileName;
      document.body.appendChild(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      setBackupStatus(`Đã xuất ${fileName} (và hiện JSON bên dưới để sao chép nhanh).`);
    } catch {
      setBackupStatus('Đã tạo JSON backup bên dưới để sao chép.');
    }
  };

  const handleCopyJson = async () => {
    if (!onExportBackup) return;
    const json = backupText || (await onExportBackup());
    setBackupText(json);
    try {
      await navigator.clipboard.writeText(json);
      setBackupStatus('Đã sao chép JSON backup vào clipboard.');
    } catch {
      setBackupStatus('Không truy cập được clipboard tự động — hãy copy trong ô JSON.');
    }
  };

  const handleFileChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file || !onImportBackup) return;
    const text = await file.text();
    const res = await onImportBackup(text);
    setBackupStatus(res.message);
    if (res.ok) setBackupText('');
    e.target.value = '';
  };

  const handlePasteImport = async () => {
    if (!onImportBackup || !backupText.trim()) {
      setBackupStatus('Hãy dán nội dung JSON hoặc chọn tệp backup trước khi khôi phục.');
      return;
    }
    const res = await onImportBackup(backupText);
    setBackupStatus(res.message);
    if (res.ok) setBackupText('');
  };

  return (
    <div className="workspace-container">
      {/* 5 Memory Levels */}
      <section className="panel" aria-label="Chọn 5 cấp độ trí nhớ">
        <div className="panel-header">
          <h2 className="panel-title">5 Progressive Memory Levels (L1–L5)</h2>
          <span className="pill pill--emerald">
            Master AI: 100% Locked (Zero Nerf)
          </span>
        </div>
        <div className="level-grid">
          {([1, 2, 3, 4, 5] as MemoryLevel[]).map((lvl) => {
            const spec = LEVEL_FOCUS_SPECS[lvl];
            const stats = profile.levelMastery[lvl - 1];
            const selected = memoryLevel === lvl;
            return (
              <button
                key={lvl}
                type="button"
                className="level-card"
                aria-pressed={selected}
                onClick={() => onChangeMemoryLevel(lvl)}
              >
                <div
                  style={{
                    width: '100%',
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                  }}
                >
                  <strong style={{ fontSize: 13 }}>{spec.title}</strong>
                  <span className="pill mono">{spec.difficultyWeight}x</span>
                </div>
                <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}>
                  {spec.subtitle}
                </span>
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 4 }}>
                  <span className="pill mono">
                    Rounds: {stats?.combatRounds ?? 0}
                  </span>
                  <span className="pill mono">
                    Score:{' '}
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

      {/* Assistance Mode + Adaptive Drill Launcher */}
      <div className="two-col-grid">
        <section className="panel" aria-label="Chế độ thực chiến và luyện tập">
          <div className="panel-header">
            <h2 className="panel-title">Assistance & Probe Policy</h2>
            <span className="pill mono">{assistanceMode}</span>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, marginBottom: 14 }}>
            {(
              [
                {
                  mode: 'CombatStandard',
                  title: 'Combat Standard (Thực chiến chuẩn)',
                  desc: 'Xấp bài vật lý không đếm số, không log bài đã ra, chấm điểm sau ván.',
                },
                {
                  mode: 'CombatProBlind',
                  title: 'Combat Pro Blind (Thực chiến mù)',
                  desc: 'Úp kín đồng nhất, thu dọn bài nhanh 1.2s, tùy chọn che bài trên tay khi Probe.',
                },
                {
                  mode: 'DrillFocused',
                  title: 'Drill Focused (Luyện điểm yếu)',
                  desc: 'Cho phép sửa đáp án ngay sau Probe để hiệu chỉnh phản xạ.',
                },
              ] as const
            ).map((opt) => (
              <button
                key={opt.mode}
                type="button"
                className="level-card"
                aria-pressed={assistanceMode === opt.mode}
                onClick={() => onChangeAssistanceMode(opt.mode)}
              >
                <strong>{opt.title}</strong>
                <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}>
                  {opt.desc}
                </span>
              </button>
            ))}
          </div>

          <div className="config-row">
            <span>Tần suất Probe (Cadence)</span>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              {(['Light', 'Standard', 'Intensive'] as ProbeCadence[]).map((c) => (
                <button
                  key={c}
                  type="button"
                  className={`btn btn--sm ${cadence === c ? 'btn--primary' : ''}`}
                  aria-pressed={cadence === c}
                  onClick={() => onChangeCadence(c)}
                >
                  {c}
                </button>
              ))}
            </div>
          </div>

          <div className="config-row">
            <span>Đồng hồ Probe</span>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              <button
                type="button"
                className={`btn btn--sm ${
                  timerPolicy.type === 'StrictTimed' ? 'btn--primary' : ''
                }`}
                onClick={() =>
                  onChangeTimerPolicy({
                    type: 'StrictTimed',
                    autoSubmitOnExpire: true,
                  })
                }
              >
                Strict Timed
              </button>
              <button
                type="button"
                className={`btn btn--sm ${
                  timerPolicy.type === 'UntimedPractice' ? 'btn--primary' : ''
                }`}
                onClick={() => onChangeTimerPolicy({ type: 'UntimedPractice' })}
              >
                Untimed
              </button>
            </div>
          </div>

          {assistanceMode === 'CombatProBlind' ? (
            <div className="config-row">
              <label htmlFor="strict-blind-hand">
                Che luôn bài trên tay khi Probe (StrictBlind)
              </label>
              <input
                id="strict-blind-hand"
                type="checkbox"
                checked={strictBlindProbeHand}
                onChange={(e) => onChangeStrictBlindHand(e.target.checked)}
              />
            </div>
          ) : null}

          {onChangeMobileHandLayout ? (
            <div className="config-row">
              <span>Bố cục 13 lá trên điện thoại</span>
              <div style={{ display: 'flex', gap: 6 }}>
                <button
                  type="button"
                  className={`btn btn--sm ${
                    mobileHandLayout === 'fan' ? 'btn--primary' : ''
                  }`}
                  onClick={() => onChangeMobileHandLayout('fan')}
                >
                  1 hàng (Vuốt)
                </button>
                <button
                  type="button"
                  className={`btn btn--sm ${
                    mobileHandLayout === 'rows' ? 'btn--primary' : ''
                  }`}
                  onClick={() => onChangeMobileHandLayout('rows')}
                >
                  2 hàng (Lớn)
                </button>
              </div>
            </div>
          ) : null}

          {onChangeBatterySaver ? (
            <div className="config-row">
              <label htmlFor="battery-saver-toggle">
                Tiết kiệm pin iPhone (Tắt blur, giữ GPU nhẹ)
              </label>
              <input
                id="battery-saver-toggle"
                type="checkbox"
                checked={batterySaver}
                onChange={(e) => onChangeBatterySaver(e.target.checked)}
              />
            </div>
          ) : null}
        </section>

        <section className="panel" aria-label="Hồ sơ điểm yếu và Adaptive Drill">
          <div className="panel-header">
            <h2 className="panel-title">Adaptive Weakness Profile & Drills</h2>
            <span className="pill pill--gold">Auto-Target: {recommended.archetype}</span>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, marginBottom: 14 }}>
            {MEMORY_ERROR_ORDER.map((err, idx) => {
              const ema = profile.errorEma[idx] ?? 0;
              const isWorst = err === recommended.worstError;
              return (
                <div key={err} className="bar-row">
                  <span style={{ color: isWorst ? 'var(--accent-gold)' : undefined }}>
                    {err}
                  </span>
                  <div className="bar-track">
                    <div
                      className={`bar-fill ${isWorst ? 'bar-fill--crimson' : ''}`}
                      style={{ width: `${Math.min(100, ema * 100)}%` }}
                    />
                  </div>
                  <span className="mono" style={{ textAlign: 'right' }}>
                    {(ema * 100).toFixed(0)}%
                  </span>
                </div>
              );
            })}
          </div>

          <div
            style={{
              padding: 12,
              borderRadius: 'var(--radius-sm)',
              border: '1px solid rgba(229, 169, 60, 0.4)',
              backgroundColor: 'var(--accent-gold-dim)',
              display: 'flex',
              justifyContent: 'space-between',
              alignItems: 'center',
              gap: 12,
              marginBottom: 12,
              flexWrap: 'wrap',
            }}
          >
            <div>
              <strong style={{ display: 'block' }}>{recInfo.title}</strong>
              <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}>
                {recInfo.description}
              </span>
            </div>
            <button
              type="button"
              className="btn btn--primary btn--sm"
              disabled={!wasmReady}
              onClick={() => onLaunchDrill(recommended.archetype)}
            >
              Chạy Drill ưu tiên
            </button>
          </div>

          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8 }}>
            {(Object.keys(DRILL_INFO) as DrillArchetype[]).map((arch) => (
              <button
                key={arch}
                type="button"
                className="btn btn--sm"
                style={{ padding: '6px 12px', whiteSpace: 'nowrap' }}
                disabled={!wasmReady}
                onClick={() => onLaunchDrill(arch)}
                title={DRILL_INFO[arch].description}
              >
                {arch}
              </button>
            ))}
          </div>
        </section>
      </div>

      {/* RuleConfig & AI Thinking Budget */}
      <div className="two-col-grid">
        <section className="panel" aria-label="Cấu hình luật Tiến Lên Miền Nam">
          <div className="panel-header">
            <h2 className="panel-title">RuleConfig (TLMN Competitive)</h2>
            <span className="pill mono">{ruleConfig.gameMode}</span>
          </div>

          <div className="config-row">
            <span>Thể thức chơi</span>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              <button
                type="button"
                className={`btn btn--sm ${
                  ruleConfig.gameMode === 'DemLa' ? 'btn--primary' : ''
                }`}
                onClick={() =>
                  onChangeRuleConfig({ ...ruleConfig, gameMode: 'DemLa' })
                }
              >
                Đếm Lá (Mặc định)
              </button>
              <button
                type="button"
                className={`btn btn--sm ${
                  ruleConfig.gameMode === 'NhatNhiBaBet' ? 'btn--primary' : ''
                }`}
                onClick={() =>
                  onChangeRuleConfig({ ...ruleConfig, gameMode: 'NhatNhiBaBet' })
                }
              >
                Nhất-Nhì-Ba-Bét
              </button>
            </div>
          </div>

          <div className="config-row">
            <label htmlFor="rule-3spades">Bắt buộc đánh 3♠ ở ván đầu</label>
            <input
              id="rule-3spades"
              type="checkbox"
              checked={ruleConfig.mustPlay3SpadesFirstGame}
              onChange={() => toggleRule('mustPlay3SpadesFirstGame')}
            />
          </div>

          <div className="config-row">
            <label htmlFor="rule-forbid2">Cấm về 2 (forbid_ending_with_2)</label>
            <input
              id="rule-forbid2"
              type="checkbox"
              checked={ruleConfig.forbidEndingWith2}
              onChange={() => toggleRule('forbidEndingWith2')}
            />
          </div>

          <div className="config-row">
            <label htmlFor="rule-4pairs">4 Đôi thông chặt không cần vòng</label>
            <input
              id="rule-4pairs"
              type="checkbox"
              checked={ruleConfig.fourPairsNoTurnNeeded}
              onChange={() => toggleRule('fourPairsNoTurnNeeded')}
            />
          </div>

          <div className="config-row">
            <label htmlFor="rule-toitrang">Cho phép Tới Trắng</label>
            <input
              id="rule-toitrang"
              type="checkbox"
              checked={ruleConfig.enableToiTrang}
              onChange={() => toggleRule('enableToiTrang')}
            />
          </div>

          <div className="config-row">
            <label htmlFor="rule-quad3">Tới Trắng: Tứ quý 3 ván đầu</label>
            <input
              id="rule-quad3"
              type="checkbox"
              checked={ruleConfig.toiTrangQuad3FirstGame}
              onChange={() => toggleRule('toiTrangQuad3FirstGame')}
            />
          </div>

          <div className="config-row">
            <label htmlFor="rule-samecolor">Tới Trắng: Đồng màu 13 lá</label>
            <input
              id="rule-samecolor"
              type="checkbox"
              checked={ruleConfig.toiTrangSameColor}
              onChange={() => toggleRule('toiTrangSameColor')}
            />
          </div>
        </section>

        <section className="panel" aria-label="Ngân sách tính toán Master AI">
          <div className="panel-header">
            <h2 className="panel-title">Master AI Worker Budget & Penalties</h2>
            <span className="pill mono">{AI_BUDGET_MS[aiBudget]} ms</span>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, marginBottom: 14 }}>
            {(
              [
                {
                  preset: 'Fast150',
                  label: 'Fast · 150 ms',
                  desc: 'Phản xạ nhanh trong Web Worker (SO-ISMCTS + Endgame Solver).',
                },
                {
                  preset: 'Master450',
                  label: 'Master · 450 ms (Khuyên dùng)',
                  desc: 'Cân bằng độ sâu cây PIMC + Gibbs determinization (mặc định cả desktop & iPhone).',
                },
                {
                  preset: 'Deep1000',
                  label: 'Deep · 1000 ms',
                  desc: 'Tối đa độ sâu suy luận Belief & Endgame MaxN.',
                },
              ] as const
            ).map((opt) => (
              <button
                key={opt.preset}
                type="button"
                className="level-card"
                aria-pressed={aiBudget === opt.preset}
                onClick={() => onChangeAiBudget(opt.preset)}
              >
                <strong>{opt.label}</strong>
                <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}>
                  {opt.desc}
                </span>
              </button>
            ))}
          </div>

          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <span className="pill mono">Heo Đen: {ruleConfig.penalties.black2}</span>
            <span className="pill mono">Heo Đỏ: {ruleConfig.penalties.red2}</span>
            <span className="pill mono">3 Đôi: {ruleConfig.penalties.threePairs}</span>
            <span className="pill mono">Tứ quý: {ruleConfig.penalties.quad}</span>
            <span className="pill mono">4 Đôi: {ruleConfig.penalties.fourPairs}</span>
          </div>
        </section>
      </div>

      {/* Backup Export/Import + iOS PWA & Benchmark */}
      <div className="two-col-grid">
        <section className="panel" aria-label="Sao lưu và khôi phục tiến trình">
          <div className="panel-header">
            <h2 className="panel-title">Backup & Persistent Data</h2>
            <span className="pill mono">
              {profile.totalMatches} trận · {matchHistory.length} lịch sử
            </span>
          </div>

          <p style={{ margin: '0 0 10px', fontSize: 12, color: 'var(--text-secondary)' }}>
            Tiến trình L1–L5, EMA 6 nhóm lỗi, cấu hình và lịch sử {matchHistory.length} ván gần
            nhất được lưu offline trong IndexedDB + localStorage (
            {storagePersisted === true
              ? 'Persistent Storage: Đã khóa'
              : storagePersisted === false
                ? 'Standard Browser Storage'
                : 'Local Storage'}
            ).
          </p>

          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', marginBottom: 10 }}>
            <button
              type="button"
              className="btn btn--primary btn--sm"
              onClick={handleExportClick}
              disabled={!onExportBackup}
            >
              Xuất Backup JSON
            </button>
            <button
              type="button"
              className="btn btn--sm"
              onClick={handleCopyJson}
              disabled={!onExportBackup}
            >
              Sao chép JSON
            </button>
            <button
              type="button"
              className="btn btn--sm"
              onClick={() => fileInputRef.current?.click()}
              disabled={!onImportBackup}
            >
              Nhập từ tệp JSON
            </button>
            <input
              ref={fileInputRef}
              type="file"
              accept=".json,application/json"
              style={{ display: 'none' }}
              aria-label="Chọn tệp JSON backup"
              onChange={handleFileChange}
            />
          </div>

          <textarea
            className="backup-textarea"
            value={backupText}
            onChange={(e) => setBackupText(e.target.value)}
            placeholder="Dán nội dung JSON backup vào đây để khôi phục, hoặc bấm Xuất Backup JSON để xem..."
            aria-label="Nội dung JSON backup"
          />

          <div
            style={{
              display: 'flex',
              justifyContent: 'space-between',
              alignItems: 'center',
              gap: 8,
              flexWrap: 'wrap',
              marginTop: 8,
            }}
          >
            <button
              type="button"
              className="btn btn--sm"
              onClick={handlePasteImport}
              disabled={!onImportBackup || !backupText.trim()}
            >
              Khôi phục từ ô JSON
            </button>

            {onResetProgress ? (
              !confirmReset ? (
                <button
                  type="button"
                  className="btn btn--ghost btn--sm"
                  onClick={() => setConfirmReset(true)}
                >
                  Đặt lại hồ sơ
                </button>
              ) : (
                <div style={{ display: 'flex', gap: 6 }}>
                  <button
                    type="button"
                    className="btn btn--danger btn--sm"
                    onClick={async () => {
                      await onResetProgress();
                      setConfirmReset(false);
                      setBackupStatus('Đã đặt lại hồ sơ về mặc định.');
                    }}
                  >
                    Xác nhận xóa
                  </button>
                  <button
                    type="button"
                    className="btn btn--ghost btn--sm"
                    onClick={() => setConfirmReset(false)}
                  >
                    Hủy
                  </button>
                </div>
              )
            ) : null}
          </div>

          {backupStatus ? (
            <div className="toast-status" role="status" style={{ marginTop: 10 }}>
              {backupStatus}
            </div>
          ) : null}
        </section>

        <section className="panel" aria-label="iOS PWA và Benchmark hiệu năng WASM">
          <div className="panel-header">
            <h2 className="panel-title">iOS Offline PWA & Master AI Benchmark</h2>
            <span
              className={`pill mono ${
                pwaStatus?.wasmCached ? 'pill--emerald' : 'pill--gold'
              }`}
            >
              {pwaStatus?.wasmCached
                ? `Offline Ready (${pwaStatus.cachedAssetCount} files)`
                : pwaStatus?.swState === 'active'
                  ? 'SW Active'
                  : 'Browser Mode'}
            </span>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 6, marginBottom: 12, fontSize: 12 }}>
            <div style={{ color: 'var(--text-secondary)' }}>
              <strong>Cài đặt trên iPhone (Standalone Offline App):</strong> Mở URL bằng{' '}
              <strong>Safari</strong> → bấm nút <strong>Chia sẻ (Share)</strong> → chọn{' '}
              <strong>Thêm vào MH chính (Add to Home Screen)</strong> → mở từ icon ngoài màn hình
              chính (tự động cache WASM + 2 Web Workers để chơi khi bật Chế độ máy bay).
            </div>
          </div>

          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', marginBottom: 10 }}>
            <button
              type="button"
              className="btn btn--primary btn--sm"
              disabled={!wasmReady || benchmarkRunning || !onRunBenchmark}
              onClick={() => onRunBenchmark?.(aiBudget)}
            >
              {benchmarkRunning
                ? 'Đang đo WASM AI...'
                : `Chạy Benchmark (${AI_BUDGET_MS[aiBudget]}ms)`}
            </button>
            <span className="pill mono">
              {pwaStatus?.isStandalone ? 'Standalone PWA' : 'Safari / Web Tab'}
            </span>
            <span className="pill mono">
              {pwaStatus?.isOnline === false ? 'Offline Mode' : 'Online'}
            </span>
          </div>

          {benchmarkReport ? (
            <div
              style={{
                display: 'flex',
                flexDirection: 'column',
                gap: 6,
                padding: 10,
                borderRadius: 'var(--radius-sm)',
                backgroundColor: 'var(--bg-canvas)',
                border: '1px solid var(--border-hairline)',
              }}
            >
              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                <span className="pill pill--emerald mono">
                  Mean: {benchmarkReport.meanElapsedMs} ms
                </span>
                <span className="pill mono">
                  Max: {benchmarkReport.maxElapsedMs} ms
                </span>
                <span className="pill mono">
                  Avg Iters: {benchmarkReport.meanIterations}
                </span>
              </div>
              {benchmarkReport.samples.map((s) => (
                <div
                  key={s.label}
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    gap: 8,
                    fontSize: 11,
                  }}
                >
                  <span>{s.label}</span>
                  <span className="mono" style={{ color: 'var(--text-secondary)' }}>
                    {s.elapsedMs}ms · {s.iterations} iters ({s.solverUsed})
                  </span>
                </div>
              ))}
            </div>
          ) : null}
        </section>
      </div>
    </div>
  );
};
