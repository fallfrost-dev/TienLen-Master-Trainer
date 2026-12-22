import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {loadBehavior,updateBehavior,behaviorKey} from './utils/behavior.ts';
import { Review } from './components/Review.tsx';
import { Puzzles } from './components/Puzzles.tsx';
import { saveBlunders } from './utils/puzzles.ts';
import { DrillsAndRulesPanel } from './components/DrillsAndRulesPanel.tsx';
import { ForensicLab } from './components/ForensicLab.tsx';
import { MemoryProbeModal } from './components/MemoryProbeModal.tsx';
import { SettingsSheet } from './components/SettingsSheet.tsx';
import { TableArena } from './components/TableArena.tsx';
import { OfflinePwaStatus, subscribePwaLifecycle } from './pwa/registerSw.ts';
import {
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
  readLocalProfile,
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
import { useFeedback } from './utils/useFeedback.ts';
import { useEngineBridge } from './workers/useEngineBridge.ts';

type WorkspaceTab = 'arena' | 'forensic' | 'drills';

const TAB_ORDER: WorkspaceTab[] = ['arena', 'forensic', 'drills'];

const TAB_META: Record<WorkspaceTab, { label: string; a11yEn: string }> = {
  arena: { label: 'Đấu Trường', a11yEn: 'Arena' },
  forensic: { label: 'Giải Phẫu', a11yEn: 'Forensic Lab' },
  drills: { label: 'Luyện Tập', a11yEn: 'Drills & Rules' },
};

const TabIcon: React.FC<{ tab: WorkspaceTab }> = ({ tab }) => {
  switch (tab) {
    case 'arena':
      return (
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
          <rect x="4" y="5" width="11" height="15" rx="2" />
          <path d="M15 8h3a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-7" />
        </svg>
      );
    case 'forensic':
      return (
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
          <path d="M4 19h16M7 15V9M12 15V5M17 15v-3" strokeLinecap="round" />
        </svg>
      );
    case 'drills':
      return (
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
          <circle cx="12" cy="12" r="8" />
          <circle cx="12" cy="12" r="3" />
        </svg>
      );
  }
};

export const App: React.FC = () => {
  const [initialPrefs] = useState<AppPreferences>(() => loadPreferences());
  const [activeTab, setActiveTab] = useState<WorkspaceTab>('arena');
  const [settingsOpen, setSettingsOpen] = useState(false);

  const [memoryLevel, setMemoryLevel] = useState<MemoryLevel>(
    initialPrefs.memoryLevel,
  );
  const [assistanceMode, setAssistanceMode] = useState<AssistanceMode>(
    initialPrefs.assistanceMode,
  );
  const [exactRecall, setExactRecall] = useState(initialPrefs.exactRecall === true);
  const [cadence, setCadence] = useState<ProbeCadence>(initialPrefs.cadence);
  const [roundLevel, setRoundLevel] = useState(initialPrefs.memoryLevel);
  const [roundTimer, setRoundTimer] = useState(initialPrefs.timerPolicy);
  const [timerPolicy, setTimerPolicy] = useState<TimerPolicy>(
    initialPrefs.timerPolicy,
  );
  const [strictBlindProbeHand, setStrictBlindProbeHand] = useState(
    initialPrefs.strictBlindProbeHand,
  );
  const [trainingAidDimIllegal, setTrainingAidDimIllegal] = useState(false);
  const [ruleConfig, setRuleConfig] = useState<RuleConfig>(
    initialPrefs.ruleConfig,
  );
  const [effects, setEffects] = useState(initialPrefs.effects);
  const { motion, cue, unlock } = useFeedback(effects);
  const [playbackMs, setPlaybackMs] = useState(initialPrefs.playbackMs);
  const [smartSelect, setSmartSelect] = useState(initialPrefs.smartSelect);
  const [aiBudget, setAiBudget] = useState(initialPrefs.aiBudget);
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
  const [storagePersisted, setStoragePersisted] = useState<boolean | null>(
    null,
  );
  const [pwaStatus, setPwaStatus] = useState<OfflinePwaStatus | undefined>(
    undefined,
  );

  const [hadLocalPrefs] = useState(hasLocalStoragePreferences);
  const [hydrated, setHydrated] = useState(false);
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
      exactRecall,
      cadence,
      timerPolicy,
      strictBlindProbeHand,
      ruleConfig,
      aiBudget,
      effects,
      playbackMs,
      pacingVersion: 2,
      smartSelect,
      mobileHandLayout,
      batterySaver,
    }),
    [
      memoryLevel,
      assistanceMode,
      exactRecall,
      cadence,
      timerPolicy,
      strictBlindProbeHand,
      ruleConfig,
      aiBudget,
      effects,
      playbackMs,
      smartSelect,
      mobileHandLayout,
      batterySaver,
    ],
  );

  useEffect(() => {
    if (!hydrated) return;
    savePreferences(currentPreferences);
    void syncStateSnapshotToIdb(profile, currentPreferences);
  }, [hydrated, currentPreferences, profile]);

  useEffect(() => {
    let active = true;
    void loadStateSnapshotFromIdb().then((recovered) => {
      if (!active) return;
      if (recovered && !readLocalProfile()) {
        setProfile(recovered.profile);
        saveUserMemoryProfile(recovered.profile);
      }
      if (!hadLocalPrefs && recovered) {
        setMemoryLevel(recovered.preferences.memoryLevel);
        setAssistanceMode(recovered.preferences.assistanceMode);
        setExactRecall(recovered.preferences.exactRecall === true);
        setCadence(recovered.preferences.cadence);
        setTimerPolicy(recovered.preferences.timerPolicy);
        setStrictBlindProbeHand(recovered.preferences.strictBlindProbeHand);
        setRuleConfig(recovered.preferences.ruleConfig);
        setAiBudget(recovered.preferences.aiBudget);
        setEffects(recovered.preferences.effects);
        setPlaybackMs(recovered.preferences.playbackMs);
        setSmartSelect(recovered.preferences.smartSelect);
        setMobileHandLayout(recovered.preferences.mobileHandLayout);
        setBatterySaver(recovered.preferences.batterySaver);
      }
      setHydrated(true);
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

  const [arena,setArena] = useState<'Master450'|'Deep1000'>();
  const [saved,setSaved] = useState(true);
  const engine = useEngineBridge(
    arena ?? aiBudget, playbackMs, activeTab === 'arena' && !settingsOpen && !previewProbe, motion,
  );

  useEffect(() => {
    if (engine.forensicReport) cue('end');
  }, [engine.forensicReport, cue]);

  useEffect(()=>{
    if(engine.forensicReport && engine.baseline===undefined && engine.review && !engine.review.error){
      const turns=engine.review.turns;
      setSaved(saveBlunders(turns));
      try {localStorage.setItem(behaviorKey,JSON.stringify(updateBehavior(loadBehavior(),turns)));}
      catch {setSaved(false);}
    }
  },[engine.review,engine.forensicReport,engine.baseline]);
  const hudContract = useMemo(
    () =>
      engine.snapshot?.hudContract ??
      createCombatHudContract(assistanceMode, {
        strictBlindProbeHand,
        immediateCorrectionInDrill: assistanceMode === 'DrillFocused',
      }),
    [engine.snapshot, assistanceMode, strictBlindProbeHand],
  );

  const effectiveAssistanceMode: AssistanceMode =
    engine.snapshot &&
    hudContract.probeFeedback === 'ImmediateCorrection'
      ? 'DrillFocused'
      : assistanceMode;

  const activeProbe = engine.activeProbe ?? previewProbe;
  const wasmReady =
    engine.tableWasmStatus === 'ready' && engine.aiWasmStatus === 'ready';

  useEffect(() => {
    if (
      engine.forensicReport &&
      lastProcessedReportRef.current !== engine.forensicReport
    ) {
      lastProcessedReportRef.current = engine.forensicReport;
      if(engine.baseline !== undefined) {setActiveTab('forensic'); return;}
      const scores = engine.roundScores ?? [0, 0, 0, 0];
      if (!arena) setProfile((prev) => {
        const updated = updateProfileFromReport(prev, engine.forensicReport!);
        saveUserMemoryProfile(updated);
        return updated;
      });
      void appendMatchRecord(scores, engine.forensicReport).then(
        (nextHistory) => {
          setMatchHistory(nextHistory);
        },
      );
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

  const handleStartRound = useCallback(
    (drillArchetype?: DrillArchetype, mode?:'Master450'|'Deep1000') => {
      setArena(mode);
      const seed =
        (Date.now() ^ Math.floor(Math.random() * 0xffff_ffff)) >>> 0;
      setPreviewProbe(null);
      setPreviewAck(null);
      cue('deal');
      setRoundLevel(exactRecall ? 5 : memoryLevel);
      setRoundTimer(timerPolicy);
      engine.startRound({
        seed,
        ruleConfig,
        exactRecall,
        memoryLevel: exactRecall ? 5 : memoryLevel,
        assistanceMode: drillArchetype ? 'DrillFocused' : assistanceMode,
        cadence,
        timerPolicy,
        drillArchetype,
        arena:!!mode, behavior:loadBehavior(),
        tacticalErrors:profile.tactical?.errors,
        tacticalBalance: profile.tactical?.balance ?? [],
        userProfile: profile,
      });
      setActiveTab('arena');
    },
    [
      engine,
      cue,
      ruleConfig,
      memoryLevel,
      assistanceMode,
      exactRecall,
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
    const history =
      matchHistory.length > 0 ? matchHistory : await loadMatchHistory();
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
    setExactRecall(parsed.data.preferences.exactRecall === true);
    setCadence(parsed.data.preferences.cadence);
    setTimerPolicy(parsed.data.preferences.timerPolicy);
    setStrictBlindProbeHand(parsed.data.preferences.strictBlindProbeHand);
    setRuleConfig(parsed.data.preferences.ruleConfig);
    setAiBudget(parsed.data.preferences.aiBudget);
    setEffects(parsed.data.preferences.effects);
    setPlaybackMs(parsed.data.preferences.playbackMs);
    setSmartSelect(parsed.data.preferences.smartSelect);
    setMobileHandLayout(parsed.data.preferences.mobileHandLayout);
    setBatterySaver(parsed.data.preferences.batterySaver);
    setMatchHistory(parsed.data.matchHistory);
    return {
      ok: true,
      message: `Đã khôi phục ${parsed.data.profile.totalMatches} trận + ${parsed.data.matchHistory.length} báo cáo.`,
    };
  }, []);

  const handleResetProgress = useCallback(async () => {
    const next = await resetAllLocalProgress();
    setProfile(next.profile);
    setMemoryLevel(next.preferences.memoryLevel);
    setAssistanceMode(next.preferences.assistanceMode);
    setExactRecall(next.preferences.exactRecall === true);
    setCadence(next.preferences.cadence);
    setTimerPolicy(next.preferences.timerPolicy);
    setStrictBlindProbeHand(next.preferences.strictBlindProbeHand);
    setRuleConfig(next.preferences.ruleConfig);
    setAiBudget(next.preferences.aiBudget);
    setEffects(next.preferences.effects);
    setPlaybackMs(next.preferences.playbackMs);
    setSmartSelect(next.preferences.smartSelect);
    setMobileHandLayout(next.preferences.mobileHandLayout);
    setBatterySaver(next.preferences.batterySaver);
    setMatchHistory(next.matchHistory);
  }, []);

  return (
    <div
      onPointerDownCapture={unlock}
      onKeyDownCapture={unlock}
      data-motion={motion ? 'on' : 'off'}
      className={`app-shell app-shell--${activeTab} ${
        batterySaver ? 'app-shell--battery-saver' : ''
      }`}
    >
      <header className="app-header">
        <div className="app-brand">
          <svg className="brand-mark" viewBox="0 0 36 36" aria-hidden="true">
            <path fill="currentColor" d="M18 2C14 9 4 12 4 20a7 7 0 0 0 12 5q0 4-5 8h14q-5-4-5-8a7 7 0 0 0 12-5C32 12 22 9 18 2Z"/>
            <path fill="#09372f" d="m18 10 4 7-4 6-4-6Z"/>
          </svg>
          <span className="brand-title">Tiến Lên</span>
        </div>

        <nav
          className="nav-tablist"
          role="tablist"
          aria-label="Không gian làm việc chính"
        >
          {TAB_ORDER.map((tab) => {
            const selected = activeTab === tab;
            const meta = TAB_META[tab];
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
                aria-label={`${meta.label} (${meta.a11yEn})`}
                aria-selected={selected}
                aria-controls={`panel-${tab}`}
                tabIndex={selected ? 0 : -1}
                onClick={() => setActiveTab(tab)}
                onKeyDown={(e) => handleTabKeyDown(e, tab)}
              >
                <span className="nav-tab__icon">
                  <TabIcon tab={tab} />
                </span>
                <span className="nav-tab__label">{meta.label}</span>
              </button>
            );
          })}
        </nav>

        <div className="header-actions">
          {pwaStatus?.updateAvailable && !engine.snapshot && !settingsOpen ? (
            <button type="button" className="btn-header" onClick={() => applyUpdateRef.current()}>
              Cập nhật PWA
            </button>
          ) : (
          <button
            type="button"
            className="btn-header"
            onClick={() => handleStartRound()}
            disabled={!wasmReady}
            aria-label="Ván mới (Master AI)"
          >
            <span aria-hidden="true">＋ </span>Ván mới
          </button>
          )}

          <button
            type="button"
            className="btn-header btn-header--settings"
            onClick={() => setSettingsOpen(true)}
            aria-label="Cấu hình"
          >
            <svg
              width="16"
              height="16"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.75"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <circle cx="12" cy="12" r="3" />
              <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.604.852.997 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
            </svg>
            <span className="btn-header__label">Cấu hình</span>
          </button>
        </div>
      </header>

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
            key={engine.roundToken}
            motion={motion}
            phase={engine.phase}
            visible={engine.visible}
            finishMotion={engine.finishMotion}
            cue={cue}
            smartSelect={smartSelect}
            inputLocked={engine.inputLocked}
            playback={engine.playback}
            snapshot={engine.snapshot}
            memoryLevel={engine.snapshot ? roundLevel : exactRecall ? 5 : memoryLevel}
            assistanceMode={effectiveAssistanceMode}
            hudContract={hudContract}
            probeActive={activeProbe !== null}
            settingsOpen={settingsOpen}
            tableWasmStatus={engine.tableWasmStatus}
            aiWasmStatus={engine.aiWasmStatus}
            wasmError={engine.wasmError}
            lastError={engine.lastError}
            lastProbeAck={engine.lastProbeAck ?? previewAck}
            mobileHandLayout={mobileHandLayout}
            trainingAidDimIllegal={trainingAidDimIllegal}
            gameMode={ruleConfig.gameMode}
            onChangeGameMode={gameMode => setRuleConfig(prev => ({ ...prev, gameMode }))}
            onStartRound={() => handleStartRound()}
            onSubmitAction={engine.submitHumanAction}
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
            progress={profile.tactical}
            report={engine.forensicReport}
            matchHistory={matchHistory}
          >
            {engine.forensicReport && <Review review={engine.review} saved={saved}
              score={engine.roundScores?.[0]} baseline={engine.baseline}
              replay={(i,shuffle)=>{engine.replay(i,shuffle); setActiveTab('arena');}} />}
          </ForensicLab>
        </div>

        <div
          id="panel-drills"
          role="tabpanel"
          aria-labelledby="tab-drills"
          className="tabpanel"
          hidden={activeTab !== 'drills'}
        >
          <DrillsAndRulesPanel
            children={<>
              <section className="editorial-section">
                <h2 className="editorial-heading">Grandmaster Arena</h2>
                <p>Đấu với Đan, Chương và An. Không ngắt ván để hỏi bài. Xem lại các quyết định khi kết thúc.</p>
                <div style={{display:'flex',gap:12,flexWrap:'wrap'}}>
                  {(['Master450','Deep1000'] as const).map(m=><button key={m} disabled={!wasmReady}
                    className="btn btn--secondary" onClick={()=>handleStartRound(undefined,m)}>
                    {m==='Master450'?'Master 450':'Deep 1000'}</button>)}
                </div>
              </section>
              <Puzzles key={matchHistory.length}/>
            </>}
            viewMode="drills"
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
            onOpenSettings={() => setSettingsOpen(true)}
            onChangeMemoryLevel={level => { setExactRecall(false); setMemoryLevel(level); }}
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

      <SettingsSheet
        effects={effects}
        onEffects={setEffects}
        playbackMs={playbackMs}
        smartSelect={smartSelect}
        onChangePlaybackMs={setPlaybackMs}
        onChangeSmartSelect={setSmartSelect}
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        memoryLevel={memoryLevel}
        assistanceMode={assistanceMode}
        exactRecall={exactRecall}
        onChangeExactRecall={setExactRecall}
        cadence={cadence}
        timerPolicy={timerPolicy}
        strictBlindProbeHand={strictBlindProbeHand}
        trainingAidDimIllegal={trainingAidDimIllegal}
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
        onChangeTrainingAidDimIllegal={setTrainingAidDimIllegal}
        onChangeRuleConfig={setRuleConfig}
        onChangeAiBudget={setAiBudget}
        onChangeMobileHandLayout={setMobileHandLayout}
        onChangeBatterySaver={setBatterySaver}
        onPreviewSampleProbe={() => {
          setPreviewAck(null);
          setPreviewProbe(exactRecall ? { ...SAMPLE_PROBE_PREVIEW } : {
            ...SAMPLE_PROBE_PREVIEW, kind: 'DeadCardInference',
            payload: { type: 'Tactical', code: 1, prompt: 'Các đối thủ còn tổng cộng bao nhiêu lá 2?', options: [] }, timeoutMs: 5000,
          });
          setActiveTab('arena');
        }}
        onApplyPwaUpdate={() => applyUpdateRef.current()}
        onExportBackup={handleExportBackup}
        onImportBackup={handleImportBackup}
        onResetProgress={handleResetProgress}
        onRunBenchmark={async (b) => {
          await engine.runDeviceBenchmark(b);
        }}
      />

      <MemoryProbeModal
        probe={activeProbe}
        memoryLevel={engine.activeProbe ? roundLevel : exactRecall ? 5 : memoryLevel}
        assistanceMode={effectiveAssistanceMode}
        timerPolicy={engine.activeProbe ? roundTimer : timerPolicy}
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
