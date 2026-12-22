import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DrillsAndRulesPanel } from '../components/DrillsAndRulesPanel.tsx';
import { ForensicLab } from '../components/ForensicLab.tsx';
import { SettingsSheet } from '../components/SettingsSheet.tsx';
import { TableArena } from '../components/TableArena.tsx';
import {
  AI_BUDGET_MS,
  createCombatHudContract,
  DEFAULT_RULE_CONFIG,
} from '../types/protocol.ts';
import {
  INITIAL_USER_MEMORY_PROFILE,
  SAMPLE_FORENSIC_REPORT,
} from '../utils/sampleData.ts';
import {
  appendMatchRecord,
  createBackupPayload,
  getDefaultPreferences,
  loadMatchHistory,
  loadPreferences,
  resetAllLocalProgress,
  restoreBackupPayload,
  savePreferences,
  sanitizePreferences,
  validateAndParseBackup,
} from '../utils/storage.ts';
import { updateProfileFromReport } from '../utils/profile.ts';

describe('Milestone 8: PWA Storage, Backup, Mobile Arena & Zero AI Nerf', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('defaults AI thinking budget to Master450 (450ms) and preserves Master strength in preferences', () => {
    const prefs = getDefaultPreferences();
    expect(prefs.aiBudget).toBe('Master450');
    expect(AI_BUDGET_MS[prefs.aiBudget]).toBe(450);

    savePreferences({ ...prefs, mobileHandLayout: 'rows', batterySaver: true });
    const loaded = loadPreferences();
    expect(loaded.aiBudget).toBe('Master450');
    expect(loaded.mobileHandLayout).toBe('rows');
    expect(loaded.batterySaver).toBe(true);
  });

  it('upgrades v1 preferences without changing training or Master settings', () => {
    const old = { memoryLevel: 5, aiBudget: 'Deep1000', batterySaver: true };
    expect(sanitizePreferences(old)).toMatchObject({ ...old, playbackMs: 2000, smartSelect: true });
    expect(sanitizePreferences({ playbackMs: 100 }).playbackMs).toBe(500);
    expect(sanitizePreferences({ playbackMs: 9999 }).playbackMs).toBe(5000);
    expect(sanitizePreferences({ playbackMs: 1200 }).playbackMs).toBe(2000);
    expect(sanitizePreferences({ pacingVersion: 2, playbackMs: 1200 }).playbackMs).toBe(1200);
    savePreferences({ ...getDefaultPreferences(), smartSelect: false, playbackMs: 1700 });
    expect(loadPreferences()).toMatchObject({ smartSelect: false, playbackMs: 1700 });
  });

  it('exports, validates, and restores full TrainerBackupV1 JSON with profile + matchHistory', async () => {
    const prefs = { ...getDefaultPreferences(), memoryLevel: 4 as const };
    const updatedProfile = updateProfileFromReport(
      INITIAL_USER_MEMORY_PROFILE,
      SAMPLE_FORENSIC_REPORT,
    );
    const history = await appendMatchRecord([15, -5, -5, -5], SAMPLE_FORENSIC_REPORT);
    expect(history).toHaveLength(1);

    const payload = createBackupPayload(updatedProfile, prefs, history);
    const json = JSON.stringify(payload);
    const parsed = validateAndParseBackup(json);
    expect(parsed.ok).toBe(true);
    if (!parsed.ok) return;

    await resetAllLocalProgress();
    expect(await loadMatchHistory()).toHaveLength(0);

    await restoreBackupPayload(parsed.data);
    expect(loadPreferences().memoryLevel).toBe(4);
    expect(await loadMatchHistory()).toHaveLength(1);

    const bad = validateAndParseBackup('{"schemaVersion":99,"app":"other"}');
    expect(bad.ok).toBe(false);

    const partialHistoryBackup = JSON.stringify({
      schemaVersion: 1,
      app: 'tienlen-master-trainer',
      profile: updatedProfile,
      prefs: {},
      matchHistory: [
        { id: 'broken', playedAtIso: '2026-12-18', roundScores: [0, 0, 0, 0], report: {} },
      ],
    });
    const sanitizedPartial = validateAndParseBackup(partialHistoryBackup);
    expect(sanitizedPartial.ok).toBe(true);
    if (sanitizedPartial.ok) {
      expect(sanitizedPartial.data.matchHistory).toHaveLength(0);
    }
  });

  it('supports touch swipe multi-select across 13 cards in TableArena and toggles layout inside SettingsSheet', () => {
    const onChangeLayout = vi.fn();
    render(
      <TableArena
        isActiveTab={true}
        snapshot={null}
        memoryLevel={2}
        assistanceMode="CombatStandard"
        hudContract={createCombatHudContract('CombatStandard')}
        probeActive={false}
        tableWasmStatus="unavailable"
        aiWasmStatus="unavailable"
        wasmError={null}
        lastError={null}
        lastProbeAck={null}
        mobileHandLayout="fan"
        onStartRound={vi.fn()}
        onSubmitAction={vi.fn()}
      />,
    );

    // Arena must stay uncluttered without inline config toolbars
    expect(screen.queryByText(/Offline Ready/i)).toBeNull();
    expect(screen.queryByText(/WASM Master/i)).toBeNull();
    expect(screen.queryByRole('button', { name: /Thử Probe Modal/i })).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: /Xem thử tay bài/i }));

    render(
      <SettingsSheet
        open={true}
        onClose={vi.fn()}
        memoryLevel={2}
        assistanceMode="CombatStandard"
        cadence="Standard"
        timerPolicy={{ type: 'StrictTimed', autoSubmitOnExpire: true }}
        strictBlindProbeHand={false}
        trainingAidDimIllegal={false}
        ruleConfig={DEFAULT_RULE_CONFIG}
        aiBudget="Master450"
        profile={INITIAL_USER_MEMORY_PROFILE}
        wasmReady={false}
        mobileHandLayout="fan"
        playbackMs={1200}
        smartSelect
        onChangePlaybackMs={() => {}}
        onChangeSmartSelect={() => {}}
        batterySaver={false}
        matchHistory={[]}
        storagePersisted={null}
        benchmarkRunning={false}
        benchmarkReport={null}
        onChangeMemoryLevel={vi.fn()}
        onChangeAssistanceMode={vi.fn()}
        onChangeCadence={vi.fn()}
        onChangeTimerPolicy={vi.fn()}
        onChangeStrictBlindHand={vi.fn()}
        onChangeTrainingAidDimIllegal={vi.fn()}
        onChangeRuleConfig={vi.fn()}
        onChangeAiBudget={vi.fn()}
        onChangeMobileHandLayout={onChangeLayout}
        onChangeBatterySaver={vi.fn()}
        onPreviewSampleProbe={vi.fn()}
        onExportBackup={vi.fn()}
        onImportBackup={vi.fn()}
        onResetProgress={vi.fn()}
        onRunBenchmark={vi.fn()}
      />,
    );

    const layoutBtn = screen.getByRole('button', {
      name: /Chuyển bố cục tay bài 2 hàng trên điện thoại/i,
    });
    fireEvent.click(layoutBtn);
    expect(onChangeLayout).toHaveBeenCalledWith('rows');

    const hand = screen.getByRole('group', { name: /Tay bài 13 lá/i });
    const card3s = screen.getByRole('button', { name: /3 Bích/i });
    const card3d = screen.getByRole('button', { name: /3 Rô/i });
    const card5c = screen.getByRole('button', { name: /5 Chuồn/i });

    // Mock elementFromPoint for jsdom swipe multi-select verification
    const origElFromPoint = document.elementFromPoint;
    let currentHit: Element = card3s;
    document.elementFromPoint = () => currentHit;

    try {
      fireEvent.pointerDown(card3s, {
        pointerType: 'touch',
        button: 0,
        clientX: 20,
        clientY: 600,
      });

      currentHit = card3d;
      fireEvent.pointerMove(hand, {
        pointerType: 'touch',
        clientX: 48,
        clientY: 600,
      });

      currentHit = card5c;
      fireEvent.pointerMove(hand, {
        pointerType: 'touch',
        clientX: 76,
        clientY: 600,
      });

      // Fast swipe directly jumping from 3♦ -> 6♠ should interpolate 5♣ cleanly
      currentHit = screen.getByRole('button', { name: /6 Bích/i });
      fireEvent.pointerMove(hand, {
        pointerType: 'touch',
        clientX: 104,
        clientY: 600,
      });

      // Release outside hand container (on window) must still close the swipe cleanly
      fireEvent.pointerUp(window, {
        pointerType: 'touch',
        clientX: 104,
        clientY: 200,
      });
    } finally {
      document.elementFromPoint = origElFromPoint;
    }

    expect(card3s).toHaveAttribute('aria-pressed', 'true');
    expect(card3d).toHaveAttribute('aria-pressed', 'true');
    expect(card5c).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('button', { name: /6 Bích/i })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
  });

  it('renders offline Match History switcher in ForensicLab and Backup controls in DrillsAndRulesPanel', () => {
    const history = [
      {
        id: 'm1',
        playedAtIso: '2026-12-18T13:00:00.000Z',
        roundScores: [18, -6, -6, -6] as [number, number, number, number],
        report: SAMPLE_FORENSIC_REPORT,
      },
    ];
    render(<ForensicLab report={null} matchHistory={history} />);
    expect(screen.getByText(/Lịch sử ván đấu \(1\)/i)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /#1 · Hạng B/i }));
    expect(screen.getByTestId('forensic-52-matrix')).toBeInTheDocument();

    const onRunBenchmark = vi.fn().mockResolvedValue(undefined);
    render(
      <DrillsAndRulesPanel
        memoryLevel={2}
        assistanceMode="CombatStandard"
        cadence="Standard"
        timerPolicy={{ type: 'StrictTimed', autoSubmitOnExpire: true }}
        strictBlindProbeHand={false}
        ruleConfig={DEFAULT_RULE_CONFIG}
        aiBudget="Master450"
        profile={INITIAL_USER_MEMORY_PROFILE}
        wasmReady={true}
        matchHistory={history}
        onChangeMemoryLevel={vi.fn()}
        onChangeAssistanceMode={vi.fn()}
        onChangeCadence={vi.fn()}
        onChangeTimerPolicy={vi.fn()}
        onChangeStrictBlindHand={vi.fn()}
        onChangeRuleConfig={vi.fn()}
        onChangeAiBudget={vi.fn()}
        onRunBenchmark={onRunBenchmark}
        onLaunchDrill={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: /Chạy Benchmark \(450ms\)/i }));
    expect(onRunBenchmark).toHaveBeenCalledWith('Master450');
  });
});
