import { DEFAULT_EFFECTS, Effects } from '../utils/storage.ts';
import React, { useEffect, useRef, useState } from 'react';
import { OfflinePwaStatus } from '../pwa/registerSw.ts';
import {
  AI_BUDGET_MS,
  AiBudgetPreset,
  AssistanceMode,
  LEVEL_FOCUS_SPECS,
  MemoryLevel,
  ProbeCadence,
  RuleConfig,
  TimerPolicy,
  UserMemoryProfile,
} from '../types/protocol.ts';
import { MobileHandLayout, StoredMatchRecord } from '../utils/storage.ts';
import { DeviceBenchmarkReport } from '../workers/useEngineBridge.ts';

export interface SettingsSheetProps {
  open: boolean;
  onClose: () => void;
  memoryLevel: MemoryLevel;
  assistanceMode: AssistanceMode;
  exactRecall?: boolean;
  onChangeExactRecall?: (value: boolean) => void;
  cadence: ProbeCadence;
  timerPolicy: TimerPolicy;
  strictBlindProbeHand: boolean;
  trainingAidDimIllegal: boolean;
  ruleConfig: RuleConfig;
  aiBudget: AiBudgetPreset;
  profile: UserMemoryProfile;
  wasmReady: boolean;
  mobileHandLayout: MobileHandLayout;
  effects?: Effects;
  onEffects?: (next: Effects) => void;
  playbackMs: number;
  smartSelect: boolean;
  onChangePlaybackMs: (ms: number) => void;
  onChangeSmartSelect: (enabled: boolean) => void;
  batterySaver: boolean;
  matchHistory: StoredMatchRecord[];
  pwaStatus?: OfflinePwaStatus;
  storagePersisted: boolean | null;
  benchmarkRunning: boolean;
  benchmarkReport: DeviceBenchmarkReport | null;
  onChangeMemoryLevel: (level: MemoryLevel) => void;
  onChangeAssistanceMode: (mode: AssistanceMode) => void;
  onChangeCadence: (cadence: ProbeCadence) => void;
  onChangeTimerPolicy: (policy: TimerPolicy) => void;
  onChangeStrictBlindHand: (strict: boolean) => void;
  onChangeTrainingAidDimIllegal: (dim: boolean) => void;
  onChangeRuleConfig: (next: RuleConfig) => void;
  onChangeAiBudget: (budget: AiBudgetPreset) => void;
  onChangeMobileHandLayout: (layout: MobileHandLayout) => void;
  onChangeBatterySaver: (enabled: boolean) => void;
  onPreviewSampleProbe: () => void;
  onApplyPwaUpdate?: () => void;
  onExportBackup: () => Promise<string> | string;
  onImportBackup: (jsonText: string) => Promise<{ ok: boolean; message: string }>;
  onResetProgress: () => Promise<void>;
  onRunBenchmark: (budget: AiBudgetPreset) => Promise<void>;
}

export const SettingsSheet: React.FC<SettingsSheetProps> = ({
  open,
  onClose,
  memoryLevel,
  assistanceMode,
  exactRecall, onChangeExactRecall,
  cadence,
  timerPolicy,
  strictBlindProbeHand,
  trainingAidDimIllegal,
  ruleConfig,
  aiBudget,
  profile,
  wasmReady,
  mobileHandLayout,
  effects = DEFAULT_EFFECTS,
  onEffects,
  playbackMs,
  smartSelect,
  onChangePlaybackMs,
  onChangeSmartSelect,
  batterySaver,
  matchHistory,
  pwaStatus,
  storagePersisted,
  benchmarkRunning,
  benchmarkReport,
  onChangeMemoryLevel,
  onChangeAssistanceMode,
  onChangeCadence,
  onChangeTimerPolicy,
  onChangeStrictBlindHand,
  onChangeTrainingAidDimIllegal,
  onChangeRuleConfig,
  onChangeAiBudget,
  onChangeMobileHandLayout,
  onChangeBatterySaver,
  onPreviewSampleProbe,
  onApplyPwaUpdate,
  onExportBackup,
  onImportBackup,
  onResetProgress,
  onRunBenchmark,
}) => {
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const [backupText, setBackupText] = useState('');
  const [backupStatus, setBackupStatus] = useState<string | null>(null);
  const [confirmReset, setConfirmReset] = useState(false);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open) {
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
  }, [open]);

  const toggleRule = (key: keyof Omit<RuleConfig, 'gameMode' | 'penalties'>) => {
    onChangeRuleConfig({
      ...ruleConfig,
      [key]: !ruleConfig[key],
    });
  };

  const handleExportClick = async () => {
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
      setBackupStatus(`Đã xuất ${fileName}.`);
    } catch {
      setBackupStatus('Đã tạo JSON sao lưu bên dưới.');
    }
  };

  const handleCopyJson = async () => {
    const json = backupText || (await onExportBackup());
    setBackupText(json);
    try {
      await navigator.clipboard.writeText(json);
      setBackupStatus('Đã sao chép JSON vào clipboard.');
    } catch {
      setBackupStatus('Hãy chọn và sao chép trực tiếp trong ô JSON.');
    }
  };

  const handleFileChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const text = await file.text();
    const res = await onImportBackup(text);
    setBackupStatus(res.message);
    if (res.ok) setBackupText('');
    e.target.value = '';
  };

  const handlePasteImport = async () => {
    if (!backupText.trim()) {
      setBackupStatus('Hãy dán nội dung JSON hoặc chọn tệp trước.');
      return;
    }
    const res = await onImportBackup(backupText);
    setBackupStatus(res.message);
    if (res.ok) setBackupText('');
  };

  if (!open) {
    return (
      <dialog ref={dialogRef} className="settings-dialog" aria-hidden="true" />
    );
  }

  return (
    <dialog
      ref={dialogRef}
      className="settings-dialog"
      aria-labelledby="settings-sheet-title"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => {
        if (e.target === dialogRef.current) {
          onClose();
        }
      }}
    >
      <div className="settings-dialog__inner">
        <div className="sheet-grabber" aria-hidden="true" />

        <header className="settings-header">
          <div>
            <h2 id="settings-sheet-title" className="settings-title">
              Cấu hình
            </h2>
            <p className="settings-subtitle">
              Tuỳ chỉnh luyện trí nhớ, luật chơi và ngoại tuyến
            </p>
          </div>
          <button
            type="button"
            className="btn-icon"
            onClick={onClose}
            aria-label="Đóng cấu hình"
          >
            ✕
          </button>
        </header>

        <div className="settings-scroll">
          {/* 1. Chế độ thực chiến & Cấp độ */}
          <section className="settings-section">
            <h3 className="editorial-heading">Luyện trí nhớ</h3>

            <div className="setting-block">
              <label className="setting-row setting-row--switch">
                <span className="setting-label">Ghi nhớ chính xác 52 lá</span>
                <input type="checkbox" className="ios-switch" checked={!!exactRecall}
                  onChange={e => onChangeExactRecall?.(e.target.checked)} />
              </label>
              {exactRecall ? <p className="setting-hint">
                Bài tập riêng cấp 5, gồm chất, người đánh và thứ tự đánh. Tắt để trở lại đếm bài chiến thuật.
              </p> : <>
              <span className="setting-label">Đếm bài chiến thuật</span>
              <div className="segmented-control" role="group" aria-label="Chọn cấp độ trí nhớ">
                {([1, 2, 3, 4, 5] as MemoryLevel[]).map((lvl) => (
                  <button
                    key={lvl}
                    type="button"
                    className="segmented-btn"
                    aria-pressed={memoryLevel === lvl}
                    onClick={() => onChangeMemoryLevel(lvl)}
                  >
                    L{lvl}
                  </button>
                ))}
              </div>
              <p className="setting-hint">
                {LEVEL_FOCUS_SPECS[memoryLevel].title} —{' '}
                {LEVEL_FOCUS_SPECS[memoryLevel].subtitle}
              </p>
              </>}
            </div>

            <div className="setting-block">
              <span className="setting-label">Môi trường hỗ trợ</span>
              <div className="segmented-control" role="group" aria-label="Chế độ thực chiến">
                {(
                  [
                    { mode: 'CombatStandard', label: 'Thực chiến' },
                    { mode: 'CombatProBlind', label: 'Pro Mù' },
                    { mode: 'DrillFocused', label: 'Luyện tập' },
                  ] as const
                ).map((item) => (
                  <button
                    key={item.mode}
                    type="button"
                    className="segmented-btn"
                    aria-pressed={assistanceMode === item.mode}
                    onClick={() => onChangeAssistanceMode(item.mode)}
                  >
                    {item.label}
                  </button>
                ))}
              </div>
            </div>

            <div className="setting-row">
              <span className="setting-label">{exactRecall ? 'Tần suất hỏi' : 'Tối đa mỗi ván'}</span>
              <div className="segmented-control segmented-control--inline" role="group" aria-label="Tần suất hỏi">
                {(['Light', 'Standard', 'Intensive'] as ProbeCadence[]).map(
                  (c) => (
                    <button
                      key={c}
                      type="button"
                      className="segmented-btn"
                      aria-pressed={cadence === c}
                      onClick={() => onChangeCadence(c)}
                    >
                      {exactRecall ? c : ({Light: "Nhẹ · 1", Standard: "Vừa · 2", Intensive: "Dày · 4"})[c]}
                    </button>
                  ),
                )}
              </div>
            </div>

            <div className="setting-row">
              <span className="setting-label">Thời gian trả lời</span>
              <div className="segmented-control segmented-control--inline" role="group" aria-label="Thời gian trả lời">
                <button
                  type="button"
                  className="segmented-btn"
                  aria-pressed={timerPolicy.type === 'StrictTimed'}
                  onClick={() =>
                    onChangeTimerPolicy({
                      type: 'StrictTimed',
                      autoSubmitOnExpire: true,
                    })
                  }
                >
                  Đếm giờ
                </button>
                <button
                  type="button"
                  className="segmented-btn"
                  aria-pressed={timerPolicy.type === 'UntimedPractice'}
                  onClick={() =>
                    onChangeTimerPolicy({ type: 'UntimedPractice' })
                  }
                >
                  Tự do
                </button>
              </div>
            </div>
            <p className="setting-hint">
              {timerPolicy.type === 'UntimedPractice'
                ? 'Tự do chỉ chấm độ chính xác. Bạn có thể suy nghĩ bao lâu tùy ý.'
                : 'Đếm giờ tính 85% theo độ chính xác, 15% theo tốc độ trên phần trả lời đúng. Bỏ trống được 0 điểm.'}
              {' '}Thay đổi áp dụng từ ván tiếp theo.
            </p>

            {assistanceMode === 'CombatProBlind' ? (
              <label className="setting-row setting-row--switch" htmlFor="cfg-strict-blind">
                <span className="setting-label">Che bài trên tay khi Probe</span>
                <input
                  id="cfg-strict-blind"
                  type="checkbox"
                  className="ios-switch"
                  checked={strictBlindProbeHand}
                  onChange={(e) => onChangeStrictBlindHand(e.target.checked)}
                />
              </label>
            ) : null}

            {assistanceMode === 'DrillFocused' ? (
              <label className="setting-row setting-row--switch" htmlFor="cfg-dim-illegal">
                <span className="setting-label">Làm mờ lá không chặn được</span>
                <input
                  id="cfg-dim-illegal"
                  type="checkbox"
                  className="ios-switch"
                  checked={trainingAidDimIllegal}
                  onChange={(e) =>
                    onChangeTrainingAidDimIllegal(e.target.checked)
                  }
                />
              </label>
            ) : null}

            <div className="setting-row">
              <span className="setting-label">Câu hỏi mẫu</span>
              <button
                type="button"
                className="btn-link"
                onClick={() => {
                  onClose();
                  onPreviewSampleProbe();
                }}
              >
                Xem thử
              </button>
            </div>
          </section>

          {/* 2. Tay bài & iPhone */}
          <section className="settings-section">
            <h3 className="editorial-heading">Bàn bài & iPhone</h3>

            {(['motion', 'sound', 'haptics'] as const).map(key => (
              <label key={key} className="setting-row setting-row--switch">
                <span className="setting-label">{key === 'motion' ? 'Chuyển động' :
                  key === 'sound' ? 'Âm thanh bàn bài' : 'Rung khi chạm (nếu hỗ trợ)'}</span>
                <input type="checkbox" id={`cfg-${key}`} className="ios-switch" checked={effects[key]}
                  onChange={e => onEffects?.({ ...effects, [key]: e.target.checked })} />
              </label>
            ))}
            {effects.sound && <label className="setting-row">
              <span className="setting-label">Âm lượng · {effects.volume}%</span>
              <input id="cfg-volume" type="range" min="0" max="100" step="5" value={effects.volume}
                onChange={e => onEffects?.({ ...effects, volume: e.target.valueAsNumber })} />
            </label>}
            <label className="setting-row" htmlFor="cfg-playback">
              <span className="setting-label">Quan sát sau khi đáp · {(playbackMs / 1000).toFixed(1).replace('.', ',')} giây</span>
              <input id="cfg-playback" type="range" min="500" max="5000" step="100"
                value={playbackMs} onChange={(e) => onChangePlaybackMs(e.target.valueAsNumber)} />
            </label>
            <p className="setting-hint">Chỉ tính khi bạn đang xem bàn và tất cả lá đã đáp.</p>
            <label className="setting-row setting-row--switch" htmlFor="cfg-smart">
              <div>
                <span className="setting-label">Smart Select</span>
                <span className="setting-sub">Chạm để chọn bộ hợp lệ. Vuốt để chọn thủ công.</span>
              </div>
              <input id="cfg-smart" type="checkbox" className="ios-switch"
                checked={smartSelect} onChange={(e) => onChangeSmartSelect(e.target.checked)} />
            </label>

            <div className="setting-row">
              <span className="setting-label">Kiểu xếp 13 lá</span>
              <div className="segmented-control segmented-control--inline" role="group" aria-label="Kiểu xếp 13 lá">
                <button
                  type="button"
                  className="segmented-btn"
                  aria-pressed={mobileHandLayout === 'fan'}
                  onClick={() => onChangeMobileHandLayout('fan')}
                >
                  1 hàng quạt
                </button>
                <button
                  type="button"
                  className="segmented-btn"
                  aria-pressed={mobileHandLayout === 'rows'}
                  aria-label="Chuyển bố cục tay bài 2 hàng trên điện thoại"
                  onClick={() => onChangeMobileHandLayout('rows')}
                >
                  2 hàng (7+6)
                </button>
              </div>
            </div>

            <label className="setting-row setting-row--switch" htmlFor="cfg-battery-saver">
              <div>
                <span className="setting-label">Tiết kiệm pin iPhone</span>
                <span className="setting-sub">
                  Giữ hiệu ứng gọn nhẹ, giảm tải GPU khi chơi lâu
                </span>
              </div>
              <input
                id="cfg-battery-saver"
                type="checkbox"
                className="ios-switch"
                checked={batterySaver}
                onChange={(e) => onChangeBatterySaver(e.target.checked)}
              />
            </label>
          </section>

          {/* 3. Luật Tiến Lên & Master AI */}
          <section className="settings-section">
            <h3 className="editorial-heading">Luật chơi & Sức mạnh AI</h3>

            <div className="setting-row">
              <span className="setting-label">Thể thức</span>
              <div className="segmented-control segmented-control--inline" role="group" aria-label="Thể thức">
                <button
                  type="button"
                  className="segmented-btn"
                  aria-pressed={ruleConfig.gameMode === 'DemLa'}
                  onClick={() =>
                    onChangeRuleConfig({ ...ruleConfig, gameMode: 'DemLa' })
                  }
                >
                  Đếm Lá
                </button>
                <button
                  type="button"
                  className="segmented-btn"
                  aria-pressed={ruleConfig.gameMode === 'NhatNhiBaBet'}
                  onClick={() =>
                    onChangeRuleConfig({
                      ...ruleConfig,
                      gameMode: 'NhatNhiBaBet',
                    })
                  }
                >
                  Nhất-Nhì-Ba-Bét
                </button>
              </div>
            </div>

            <p className="setting-hint">
              {ruleConfig.gameMode === 'NhatNhiBaBet'
                ? !exactRecall ? 'Chơi đến khi có người về ba.' : 'Chơi đến khi có người về ba. Cuối ván có thể thêm ' +
                  (cadence === 'Light' ? '1 câu' : 'tối đa 2 câu') + ' về thứ tự về và người còn bài.'
                : 'Ván kết thúc khi người đầu tiên hết bài.'}
            </p>
            <label className="setting-row setting-row--switch" htmlFor="cfg-3s">
              <span className="setting-label">Bắt buộc đánh 3♠ ván đầu</span>
              <input
                id="cfg-3s"
                type="checkbox"
                className="ios-switch"
                checked={ruleConfig.mustPlay3SpadesFirstGame}
                onChange={() => toggleRule('mustPlay3SpadesFirstGame')}
              />
            </label>

            <label className="setting-row setting-row--switch" htmlFor="cfg-forbid2">
              <span className="setting-label">Cấm về 2</span>
              <input
                id="cfg-forbid2"
                type="checkbox"
                className="ios-switch"
                checked={ruleConfig.forbidEndingWith2}
                onChange={() => toggleRule('forbidEndingWith2')}
              />
            </label>

            <label className="setting-row setting-row--switch" htmlFor="cfg-4p">
              <span className="setting-label">4 Đôi thông chặt không cần vòng</span>
              <input
                id="cfg-4p"
                type="checkbox"
                className="ios-switch"
                checked={ruleConfig.fourPairsNoTurnNeeded}
                onChange={() => toggleRule('fourPairsNoTurnNeeded')}
              />
            </label>

            <label className="setting-row setting-row--switch" htmlFor="cfg-tt">
              <span className="setting-label">Cho phép Tới Trắng</span>
              <input
                id="cfg-tt"
                type="checkbox"
                className="ios-switch"
                checked={ruleConfig.enableToiTrang}
                onChange={() => toggleRule('enableToiTrang')}
              />
            </label>

            <label className="setting-row setting-row--switch" htmlFor="cfg-q3">
              <span className="setting-label">Tới Trắng: Tứ quý 3 ván đầu</span>
              <input
                id="cfg-q3"
                type="checkbox"
                className="ios-switch"
                checked={ruleConfig.toiTrangQuad3FirstGame}
                onChange={() => toggleRule('toiTrangQuad3FirstGame')}
              />
            </label>

            <label className="setting-row setting-row--switch" htmlFor="cfg-sc">
              <span className="setting-label">Tới Trắng: Đồng màu 13 lá</span>
              <input
                id="cfg-sc"
                type="checkbox"
                className="ios-switch"
                checked={ruleConfig.toiTrangSameColor}
                onChange={() => toggleRule('toiTrangSameColor')}
              />
            </label>

            <div className="setting-block">
              <span className="setting-label">
                Master AI Worker Budget ({AI_BUDGET_MS[aiBudget]} ms)
              </span>
              <div className="segmented-control" role="group" aria-label="Ngân sách AI">
                {(
                  [
                    { preset: 'Fast150', label: '150ms' },
                    { preset: 'Master450', label: 'Master 450ms' },
                    { preset: 'Deep1000', label: '1000ms' },
                  ] as const
                ).map((opt) => (
                  <button
                    key={opt.preset}
                    type="button"
                    className="segmented-btn"
                    aria-pressed={aiBudget === opt.preset}
                    onClick={() => onChangeAiBudget(opt.preset)}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
              <p className="setting-hint">
                Thối Heo đen {ruleConfig.penalties.black2} · Đỏ{' '}
                {ruleConfig.penalties.red2} · Tứ quý {ruleConfig.penalties.quad} · 4 đôi thông{' '}
                {ruleConfig.penalties.fourPairs}
              </p>
            </div>
          </section>

          {/* 4. Trạng thái PWA, Benchmark & Sao lưu */}
          <section className="settings-section">
            <h3 className="editorial-heading">Ngoại tuyến, Benchmark & Dữ liệu</h3>

            <div className="setting-telemetry">
              <span>
                Trạng thái:{' '}
                <strong>
                  {pwaStatus?.wasmCached
                    ? pwaStatus.isOnline
                      ? `Offline Ready (${pwaStatus.cachedAssetCount} tệp)`
                      : 'Đang chạy Offline'
                    : pwaStatus?.swState === 'active'
                      ? 'SW Active'
                      : 'Trình duyệt'}
                </strong>
              </span>
              <span>
                Engine:{' '}
                <strong>
                  {wasmReady
                    ? `WASM Master · ${AI_BUDGET_MS[aiBudget]}ms`
                    : 'Đang chờ WASM'}
                </strong>
              </span>
              {pwaStatus?.updateAvailable && onApplyPwaUpdate ? (
                <button
                  type="button"
                  className="btn btn--primary btn--sm"
                  onClick={onApplyPwaUpdate}
                >
                  Cập nhật PWA
                </button>
              ) : null}
            </div>

            <p className="setting-hint">
              Trên iPhone Safari: bấm <strong>Chia sẻ (Share)</strong> →{' '}
              <strong>Thêm vào MH chính</strong> để cài thành app độc lập chơi
              offline.
            </p>

            <div className="setting-row">
              <span className="setting-label">Đo tốc độ WASM trên máy này</span>
              <button
                type="button"
                className="btn btn--secondary btn--sm"
                disabled={!wasmReady || benchmarkRunning}
                onClick={() => void onRunBenchmark(aiBudget)}
              >
                {benchmarkRunning
                  ? 'Đang đo…'
                  : `Chạy Benchmark (${AI_BUDGET_MS[aiBudget]}ms)`}
              </button>
            </div>

            {benchmarkReport ? (
              <div className="benchmark-summary mono">
                <div>
                  Mean {benchmarkReport.meanElapsedMs}ms · Max{' '}
                  {benchmarkReport.maxElapsedMs}ms · Avg{' '}
                  {benchmarkReport.meanIterations} iters
                </div>
                {benchmarkReport.samples.map((s) => (
                  <div key={s.label} className="benchmark-summary__row">
                    <span>{s.label}</span>
                    <span>
                      {s.elapsedMs}ms · {s.iterations} ({s.solverUsed})
                    </span>
                  </div>
                ))}
              </div>
            ) : null}

            <details className="setting-details">
              <summary>
                Sao lưu & khôi phục dữ liệu ({profile.totalMatches} trận ·{' '}
                {matchHistory.length} lịch sử
                {storagePersisted ? ' · Đã khóa lưu trữ' : ''})
              </summary>
              <div className="setting-details__body">
                <div className="backup-actions">
                  <button
                    type="button"
                    className="btn btn--secondary btn--sm"
                    onClick={handleExportClick}
                  >
                    Xuất JSON
                  </button>
                  <button
                    type="button"
                    className="btn btn--secondary btn--sm"
                    onClick={handleCopyJson}
                  >
                    Sao chép
                  </button>
                  <button
                    type="button"
                    className="btn btn--secondary btn--sm"
                    onClick={() => fileInputRef.current?.click()}
                  >
                    Nhập tệp JSON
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
                  placeholder="Dán JSON backup tại đây nếu cần khôi phục…"
                  aria-label="Nội dung JSON backup"
                />

                <div className="backup-footer">
                  <button
                    type="button"
                    className="btn btn--secondary btn--sm"
                    onClick={handlePasteImport}
                    disabled={!backupText.trim()}
                  >
                    Khôi phục từ ô JSON
                  </button>

                  {!confirmReset ? (
                    <button
                      type="button"
                      className="btn-link"
                      onClick={() => setConfirmReset(true)}
                    >
                      Đặt lại hồ sơ
                    </button>
                  ) : (
                    <div style={{ display: 'flex', gap: 10 }}>
                      <button
                        type="button"
                        className="btn btn--secondary-danger btn--sm"
                        onClick={async () => {
                          await onResetProgress();
                          setConfirmReset(false);
                          setBackupStatus('Đã đặt lại hồ sơ.');
                        }}
                      >
                        Xác nhận xóa
                      </button>
                      <button
                        type="button"
                        className="btn-link"
                        onClick={() => setConfirmReset(false)}
                      >
                        Hủy
                      </button>
                    </div>
                  )}
                </div>

                {backupStatus ? (
                  <div className="setting-hint" role="status">
                    {backupStatus}
                  </div>
                ) : null}
              </div>
            </details>
          </section>
        </div>
      </div>
    </dialog>
  );
};
