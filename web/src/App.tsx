import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { DrillsAndRulesPanel } from './components/DrillsAndRulesPanel.tsx';
import { ForensicLab } from './components/ForensicLab.tsx';
import { MemoryProbeModal } from './components/MemoryProbeModal.tsx';
import { TableArena } from './components/TableArena.tsx';
import { OfflinePwaStatus, subscribePwaLifecycle } from './pwa/registerSw.ts';
import {
  AI_BUDGET_MS,
  AiBudgetPreset,
  AssistanceMode,
  createCombatHudContract,
  DrillArchetype,
  MemoryLevel,
  ProbeAnswer,
  ProbeCadence,
  ProbeInstance,
  RuleConfig,
  TimerPolicy,
  UserMemoryProfile,
} from './types/protocol.ts';
import {
  loadUserMemoryProfile,
  saveUserMemoryProfile,
  updateProfileFromReport,
} from './utils/profile.ts';
import { SAMPLE_PROBE_PREVIEW } from './utils/sampleData.ts';
import {
  appendMatchRecord,
  AppPreferences,
  createBackupPayload,
  hasLocalStoragePreferences,
  loadMatchHistory,
  loadPreferences,
  loadStateSnapshotFromIdb,
  MobileHandLayout,
  requestPersistentStorage,
  resetAllLocalProgress,
  restoreBackupPayload,
  savePreferences,
  StoredMatchRecord,
  syncStateSnapshotToIdb,
  validateAndParseBackup,
} from './utils/storage.ts';
import { useEngineBridge } from './workers/useEngineBridge.ts';

type WorkspaceTab = 'arena' | 'forensic' | 'drills';

const TAB_ORDER: WorkspaceTab[] = ['arena', 'forensic', 'drills'];

const TAB_LABELS: Record<WorkspaceTab, { full: string; short: string }> = {
  arena: { full: 'Arena · Đấu Trường', short: 'Đấu Trường' },
  forensic: { full: 'Forensic Lab · Giải Phẫu', short: 'Giải Phẫu' },
  drills: { full: 'Drills & Rules · Luyện Tập', short: 'Luyện Tập' },
};

export const App: React.FC = () => {
  const [initialPrefs] = useState<AppPreferences>(() => loadPreferences());
  const [activeTab, setActiveTab] = useState<WorkspaceTab>('arena');
  const [memoryLevel, setMemoryLevel] = useState<MemoryLevel>(
    initialPrefs.memoryLevel,
  );
  const [assistanceMode, setAssistanceMode] = useState<AssistanceMode>(
    initialPrefs.assistanceMode,
  );
  const [cadence, setCadence] = useState<ProbeCadence>(initialPrefs.cadence);
  const [timerPolicy, setTimerPolicy] = useState<TimerPolicy>(
    initialPrefs.timerPolicy,
  );
  const [strictBlindProbeHand, setStrictBlindProbeHand] = useState(
    initialPrefs.strictBlindProbeHand,
  );
  const [ruleConfig, setRuleConfig] = useState<RuleConfig>(
    initialPrefs.ruleConfig,
  );
  const [aiBudget, setAiBudget] = useState<AiBudgetPreset>(
    initialPrefs.aiBudget,
  );
  const [mobileHandLayout, setMobileHandLayout] = useState<MobileHandLayout>(
    initialPrefs.mobileHandLayout,
  );
  const [batterySaver, setBatterySaver] = useState<boolean>(
    initialPrefs.batterySaver,
  );

  const [profile, setProfile] = useState<UserMemoryProfile>(() =>
    loadUserMemoryProfile(),
  );
  const [matchHistory, setMatchHistory] = useState<StoredMatchRecord[]>([]);
  const [storagePersisted, setStoragePersisted] = useState<boolean | null>(null);
  const [pwaStatus, setPwaStatus] = useState<OfflinePwaStatus | undefined>(
    undefined,
  );
  const [installBannerDismissed, setInstallBannerDismissed] = useState(false);

  const idbHydratedRef = useRef(false);
  const applyUpdateRef = useRef<() => void>(() => {});
  const lastProcessedReportRef = useRef<object | null>(null);
  const [previewProbe, setPreviewProbe] = useState<ProbeInstance | null>(null);
  const [previewAck, setPreviewAck] = useState<{
    probeId: number;
    latencyMs: number;
  } | null>(null);

  const tabRefs = useRef<Record<WorkspaceTab, HTMLButtonElement | null>>({
    arena: null,
    forensic: null,
    drills: null,
  });

  const currentPreferences = useMemo<AppPreferences>(
    () => ({
      memoryLevel,
      assistanceMode,
      cadence,
      timerPolicy,
      strictBlindProbeHand,
      ruleConfig,
      aiBudget,
      mobileHandLayout,
      batterySaver,
    }),
    [
      memoryLevel,
      assistanceMode,
      cadence,
      timerPolicy,
      strictBlindProbeHand,
      ruleConfig,
      aiBudget,
      mobileHandLayout,
      batterySaver,
    ],
  );

  useEffect(() => {
    savePreferences(currentPreferences);
    if (idbHydratedRef.current) {
      void syncStateSnapshotToIdb(profile, currentPreferences);
    }
  }, [currentPreferences, profile]);

  useEffect(() => {
    let active = true;
    const hadLocalPrefs = hasLocalStoragePreferences();
    void loadStateSnapshotFromIdb().then((recovered) => {
      idbHydratedRef.current = true;
      if (!active) return;
      if (!hadLocalPrefs && recovered) {
        setProfile(recovered.profile);
        saveUserMemoryProfile(recovered.profile);
        setMemoryLevel(recovered.preferences.memoryLevel);
        setAssistanceMode(recovered.preferences.assistanceMode);
        setCadence(recovered.preferences.cadence);
        setTimerPolicy(recovered.preferences.timerPolicy);
        setStrictBlindProbeHand(recovered.preferences.strictBlindProbeHand);
        setRuleConfig(recovered.preferences.ruleConfig);
        setAiBudget(recovered.preferences.aiBudget);
        setMobileHandLayout(recovered.preferences.mobileHandLayout);
        setBatterySaver(recovered.preferences.batterySaver);
        savePreferences(recovered.preferences);
      } else {
        void syncStateSnapshotToIdb(profile, currentPreferences);
      }
    });
    void loadMatchHistory().then((list) => {
      if (active) setMatchHistory(list);
    });
    void requestPersistentStorage().then((res) => {
      if (active && res.supported) setStoragePersisted(res.persisted);
    });

    const sw = subscribePwaLifecycle((next) => {
      if (active) setPwaStatus(next);
    });
    applyUpdateRef.current = sw.applyUpdate;
    return () => {
      active = false;
      sw.cleanup();
    };
  }, []);

  const engine = useEngineBridge(aiBudget);

  const hudContract = useMemo(
    () =>
      engine.snapshot?.hudContract ??
      createCombatHudContract(assistanceMode, {
        strictBlindProbeHand,
        immediateCorrectionInDrill: assistanceMode === 'DrillFocused',
      }),
    [engine.snapshot, assistanceMode, strictBlindProbeHand],
  );

  const activeProbe = engine.activeProbe ?? previewProbe;
  const wasmReady =
    engine.tableWasmStatus === 'ready' && engine.aiWasmStatus === 'ready';

  // Auto-open Forensic Lab & persist UserMemoryProfile + MatchHistory when a live match finishes
  useEffect(() => {
    if (
      engine.forensicReport &&
      lastProcessedReportRef.current !== engine.forensicReport
    ) {
      lastProcessedReportRef.current = engine.forensicReport;
      const scores = engine.roundScores ?? [0, 0, 0, 0];
      setProfile((prev) => {
        const updated = updateProfileFromReport(prev, engine.forensicReport!);
        saveUserMemoryProfile(updated);
        return updated;
      });
      void appendMatchRecord(scores, engine.forensicReport).then((nextHistory) => {
        setMatchHistory(nextHistory);
      });
      setActiveTab('forensic');
    }
  }, [engine.forensicReport, engine.roundScores]);

  const handleTabKeyDown = (
    e: React.KeyboardEvent<HTMLButtonElement>,
    tab: WorkspaceTab,
  ) => {
    const idx = TAB_ORDER.indexOf(tab);
    if (idx === -1) return;
    if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
      e.preventDefault();
      const delta = e.key === 'ArrowRight' ? 1 : -1;
      const next =
        TAB_ORDER[(idx + delta + TAB_ORDER.length) % TAB_ORDER.length]!;
      setActiveTab(next);
      tabRefs.current[next]?.focus();
    }
  };

  const handleToggleCombatMode = useCallback((combat: boolean) => {
    setAssistanceMode(combat ? 'CombatStandard' : 'DrillFocused');
  }, []);

  const handleStartRound = useCallback(
    (drillArchetype?: DrillArchetype) => {
      const seed = (Date.now() ^ Math.floor(Math.random() * 0xffff_ffff)) >>> 0;
      setPreviewProbe(null);
      setPreviewAck(null);
      engine.startRound({
        seed,
        ruleConfig,
        memoryLevel,
        assistanceMode: drillArchetype ? 'DrillFocused' : assistanceMode,
        cadence,
        timerPolicy,
        drillArchetype,
        userProfile: profile,
      });
      setActiveTab('arena');
    },
    [
      engine,
      ruleConfig,
      memoryLevel,
      assistanceMode,
      cadence,
      timerPolicy,
      profile,
    ],
  );

  const handleProbeSubmit = useCallback(
    (
      probeId: number,
      answer: ProbeAnswer | null,
      latencyMs: number,
      timedOut: boolean,
    ) => {
      if (previewProbe && previewProbe.probeId === probeId) {
        setPreviewProbe(null);
        setPreviewAck({ probeId, latencyMs });
        return;
      }
      engine.submitProbeAnswer(probeId, answer, latencyMs, timedOut);
    },
    [engine, previewProbe],
  );

  const handleExportBackup = useCallback(async () => {
    const history = matchHistory.length > 0 ? matchHistory : await loadMatchHistory();
    const payload = createBackupPayload(profile, currentPreferences, history);
    return JSON.stringify(payload, null, 2);
  }, [matchHistory, profile, currentPreferences]);

  const handleImportBackup = useCallback(async (jsonText: string) => {
    const parsed = validateAndParseBackup(jsonText);
    if (!parsed.ok) {
      return { ok: false, message: parsed.error };
    }
    await restoreBackupPayload(parsed.data);
    setProfile(parsed.data.profile);
    setMemoryLevel(parsed.data.preferences.memoryLevel);
    setAssistanceMode(parsed.data.preferences.assistanceMode);
    setCadence(parsed.data.preferences.cadence);
    setTimerPolicy(parsed.data.preferences.timerPolicy);
    setStrictBlindProbeHand(parsed.data.preferences.strictBlindProbeHand);
    setRuleConfig(parsed.data.preferences.ruleConfig);
    setAiBudget(parsed.data.preferences.aiBudget);
    setMobileHandLayout(parsed.data.preferences.mobileHandLayout);
    setBatterySaver(parsed.data.preferences.batterySaver);
    setMatchHistory(parsed.data.matchHistory);
    return {
      ok: true,
      message: `Đã khôi phục ${parsed.data.profile.totalMatches} trận + ${parsed.data.matchHistory.length} báo cáo lịch sử.`,
    };
  }, []);

  const handleResetProgress = useCallback(async () => {
    const next = await resetAllLocalProgress();
    setProfile(next.profile);
    setMemoryLevel(next.preferences.memoryLevel);
    setAssistanceMode(next.preferences.assistanceMode);
    setCadence(next.preferences.cadence);
    setTimerPolicy(next.preferences.timerPolicy);
    setStrictBlindProbeHand(next.preferences.strictBlindProbeHand);
    setRuleConfig(next.preferences.ruleConfig);
    setAiBudget(next.preferences.aiBudget);
    setMobileHandLayout(next.preferences.mobileHandLayout);
    setBatterySaver(next.preferences.batterySaver);
    setMatchHistory(next.matchHistory);
  }, []);

  const showIosInstallHint =
    !!pwaStatus?.isIosSafari &&
    !pwaStatus.isStandalone &&
    !installBannerDismissed;

  return (
    <div
      className={`app-shell ${batterySaver ? 'app-shell--battery-saver' : ''}`}
    >
      <header className="app-header">
        <div className="app-brand">
          <span className="brand-accent" aria-hidden="true" />
          <span className="brand-mark brand-mark--full">
            TIẾN LÊN // MASTER TRAINER
          </span>
          <span className="brand-mark brand-mark--short" aria-hidden="true">
            TIẾN LÊN // AI
          </span>
        </div>

        <nav
          className="nav-tablist"
          role="tablist"
          aria-label="Không gian làm việc chính"
        >
          {TAB_ORDER.map((tab) => {
            const selected = activeTab === tab;
            return (
              <button
                key={tab}
                ref={(el) => {
                  tabRefs.current[tab] = el;
                }}
                id={`tab-${tab}`}
                type="button"
                role="tab"
                className="nav-tab"
                aria-selected={selected}
                aria-controls={`panel-${tab}`}
                tabIndex={selected ? 0 : -1}
                onClick={() => setActiveTab(tab)}
                onKeyDown={(e) => handleTabKeyDown(e, tab)}
              >
                <span className="nav-tab__full">{TAB_LABELS[tab].full}</span>
                <span className="nav-tab__short" aria-hidden="true">
                  {TAB_LABELS[tab].short}
                </span>
              </button>
            );
          })}
        </nav>

        <div className="header-telemetry">
          {pwaStatus?.wasmCached ? (
            <span className="pill mono pill--emerald">
              {pwaStatus.isOnline ? 'Offline Ready' : 'Offline Active'}
            </span>
          ) : pwaStatus && !pwaStatus.isOnline ? (
            <span className="pill mono pill--crimson">Offline</span>
          ) : null}

          {pwaStatus?.updateAvailable ? (
            <button
              type="button"
              className="btn btn--primary btn--sm"
              onClick={() => applyUpdateRef.current()}
            >
              Cập nhật PWA
            </button>
          ) : null}

          <span
            className={`pill mono ${
              wasmReady ? 'pill--emerald' : 'pill--gold'
            }`}
          >
            {wasmReady
              ? `WASM Master · ${AI_BUDGET_MS[aiBudget]}ms`
              : 'WASM M5b Pending'}
          </span>
        </div>
      </header>

      {showIosInstallHint ? (
        <div className="ios-install-banner" role="note">
          <span>
            Trên iPhone Safari: bấm <strong>Chia sẻ (Share)</strong> →{' '}
            <strong>Thêm vào MH chính</strong> để chạy như app độc lập & chơi offline.
          </span>
          <button
            type="button"
            className="btn btn--ghost btn--sm"
            onClick={() => setInstallBannerDismissed(true)}
          >
            Đã hiểu
          </button>
        </div>
      ) : null}

      <main className="app-main">
        <div
          id="panel-arena"
          role="tabpanel"
          aria-labelledby="tab-arena"
          className="tabpanel"
          hidden={activeTab !== 'arena'}
        >
          <TableArena
            isActiveTab={activeTab === 'arena'}
            snapshot={engine.snapshot}
            memoryLevel={memoryLevel}
            assistanceMode={assistanceMode}
            hudContract={hudContract}
            probeActive={activeProbe !== null}
            tableWasmStatus={engine.tableWasmStatus}
            aiWasmStatus={engine.aiWasmStatus}
            wasmError={engine.wasmError}
            lastError={engine.lastError}
            lastProbeAck={engine.lastProbeAck ?? previewAck}
            mobileHandLayout={mobileHandLayout}
            onChangeMobileHandLayout={setMobileHandLayout}
            onToggleCombatMode={handleToggleCombatMode}
            onStartRound={() => handleStartRound()}
            onSubmitAction={engine.submitHumanAction}
            onPreviewSampleProbe={() => {
              setPreviewAck(null);
              setPreviewProbe({ ...SAMPLE_PROBE_PREVIEW });
            }}
          />
        </div>

        <div
          id="panel-forensic"
          role="tabpanel"
          aria-labelledby="tab-forensic"
          className="tabpanel"
          hidden={activeTab !== 'forensic'}
        >
          <ForensicLab
            report={engine.forensicReport}
            matchHistory={matchHistory}
          />
        </div>

        <div
          id="panel-drills"
          role="tabpanel"
          aria-labelledby="tab-drills"
          className="tabpanel"
          hidden={activeTab !== 'drills'}
        >
          <DrillsAndRulesPanel
            memoryLevel={memoryLevel}
            assistanceMode={assistanceMode}
            cadence={cadence}
            timerPolicy={timerPolicy}
            strictBlindProbeHand={strictBlindProbeHand}
            ruleConfig={ruleConfig}
            aiBudget={aiBudget}
            profile={profile}
            wasmReady={wasmReady}
            mobileHandLayout={mobileHandLayout}
            batterySaver={batterySaver}
            matchHistory={matchHistory}
            pwaStatus={pwaStatus}
            storagePersisted={storagePersisted}
            benchmarkRunning={engine.benchmarkRunning}
            benchmarkReport={engine.benchmarkReport}
            onChangeMemoryLevel={setMemoryLevel}
            onChangeAssistanceMode={setAssistanceMode}
            onChangeCadence={setCadence}
            onChangeTimerPolicy={setTimerPolicy}
            onChangeStrictBlindHand={setStrictBlindProbeHand}
            onChangeRuleConfig={setRuleConfig}
            onChangeAiBudget={setAiBudget}
            onChangeMobileHandLayout={setMobileHandLayout}
            onChangeBatterySaver={setBatterySaver}
            onExportBackup={handleExportBackup}
            onImportBackup={handleImportBackup}
            onResetProgress={handleResetProgress}
            onRunBenchmark={async (b) => {
              await engine.runDeviceBenchmark(b);
            }}
            onLaunchDrill={(arch) => handleStartRound(arch)}
          />
        </div>
      </main>

      <MemoryProbeModal
        probe={activeProbe}
        memoryLevel={memoryLevel}
        assistanceMode={assistanceMode}
        timerPolicy={timerPolicy}
        strictBlindProbeHand={hudContract.strictBlindProbeHand}
        immediateFeedback={engine.lastProbeAck?.immediateFeedback ?? null}
        onSubmit={handleProbeSubmit}
        onDismissPreview={
          !engine.activeProbe && previewProbe
            ? () => setPreviewProbe(null)
            : undefined
        }
      />
    </div>
  );
};

export default App;
