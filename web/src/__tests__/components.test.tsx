import { act, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { App } from '../App.tsx';
import { DrillsAndRulesPanel } from '../components/DrillsAndRulesPanel.tsx';
import { ForensicLab } from '../components/ForensicLab.tsx';
import { MemoryProbeModal } from '../components/MemoryProbeModal.tsx';
import { TableArena } from '../components/TableArena.tsx';
import {
  createCombatHudContract,
  DEFAULT_RULE_CONFIG,
  ProbeInstance,
} from '../types/protocol.ts';
import {
  INITIAL_USER_MEMORY_PROFILE,
  SAMPLE_FORENSIC_REPORT,
} from '../utils/sampleData.ts';

describe('Minimalist UI Workspaces & Accessibility Tests', () => {
  it('navigates the 3 top-level tabs via ArrowLeft/ArrowRight keyboard shortcuts', async () => {
    await act(async () => { render(<App />); });
    const arenaTab = screen.getByRole('tab', { name: /Arena/i });
    const forensicTab = screen.getByRole('tab', { name: /Forensic Lab/i });
    const drillsTab = screen.getByRole('tab', { name: /Drills & Rules/i });

    expect(arenaTab).toHaveAttribute('aria-selected', 'true');
    arenaTab.focus();
    fireEvent.keyDown(arenaTab, { key: 'ArrowRight' });
    expect(forensicTab).toHaveAttribute('aria-selected', 'true');

    fireEvent.keyDown(forensicTab, { key: 'ArrowRight' });
    expect(drillsTab).toHaveAttribute('aria-selected', 'true');

    fireEvent.keyDown(drillsTab, { key: 'ArrowLeft' });
    expect(forensicTab).toHaveAttribute('aria-selected', 'true');
  });

  it('enforces No-Assistance Combat Mode HUD and makes table inert during active probe', () => {
    const hud = createCombatHudContract('CombatStandard');
    const { container } = render(
      <TableArena
        isActiveTab={true}
        snapshot={null}
        memoryLevel={2}
        assistanceMode="CombatStandard"
        hudContract={hud}
        probeActive={true}
        tableWasmStatus="unavailable"
        aiWasmStatus="unavailable"
        wasmError="Pending M5b"
        lastError={null}
        lastProbeAck={null}
        onToggleCombatMode={vi.fn()}
        onStartRound={vi.fn()}
        onSubmitAction={vi.fn()}
        onPreviewSampleProbe={vi.fn()}
      />,
    );

    expect(screen.getByTestId('combat-hud-enforced')).toBeInTheDocument();
    expect(screen.queryByTestId('hud-card-counter')).toBeNull();
    expect(screen.getByTestId('center-trick')).toHaveClass(
      'arena-table-stage--veiled',
    );
    expect(container.querySelector('[aria-hidden="true"]')).toBeInTheDocument();
  });

  it('opens MemoryProbeModal via native <dialog> and submits 1-attempt MissingSuitRecall answer', () => {
    const probe: ProbeInstance = {
      probeId: 77,
      kind: 'MissingSuitRecall',
      firedAtEventSeq: 6,
      lastRelevantEventSeq: 4,
      playedCardsAtFire: 7,
      window: 'TrickBoundary',
      payload: { type: 'MissingSuit', rank: 12, polarity: 'Unseen' },
      timeoutMs: 7000,
    };
    const onSubmit = vi.fn();

    render(
      <MemoryProbeModal
        probe={probe}
        memoryLevel={1}
        assistanceMode="CombatStandard"
        timerPolicy={{ type: 'UntimedPractice' }}
        strictBlindProbeHand={false}
        onSubmit={onSubmit}
      />,
    );

    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveAttribute('open');

    // Select ♠ (bit 1) and ♥ (bit 8) => suitMask = 9
    fireEvent.click(screen.getByRole('button', { name: /Bích/i }));
    fireEvent.click(screen.getByRole('button', { name: /Cơ/i }));

    const submitBtn = screen.getByRole('button', { name: /Xác nhận/i });
    fireEvent.click(submitBtn);

    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onSubmit.mock.calls[0]?.[0]).toBe(77);
    expect(onSubmit.mock.calls[0]?.[1]).toEqual({
      type: 'SuitMask',
      suitMask: 9,
    });
    expect(onSubmit.mock.calls[0]?.[3]).toBe(false);
    expect(submitBtn).toBeDisabled();
  });

  it('separates a possible counter from a probability judgment', () => {
    const probe: ProbeInstance = {
      probeId: 97, kind: 'DeadCardInference', firedAtEventSeq: 31,
      lastRelevantEventSeq: 29, playedCardsAtFire: 20, window: 'TrickBoundary',
      payload: { type: 'CanBeat', target: {kind: {type: 'Pair'}, mask: 3, highCard: 1} },
      timeoutMs: 9000,
    };
    const onSubmit = vi.fn();
    const modal = (p: ProbeInstance) => <MemoryProbeModal probe={p} memoryLevel={5}
      assistanceMode="CombatStandard" timerPolicy={{ type: 'UntimedPractice' }}
      strictBlindProbeHand={false} onSubmit={onSubmit} />;
    const view = render(modal(probe));
    expect(screen.getByText(/Nếu mở vòng/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', {name: 'Không thể'}));
    fireEvent.click(screen.getByRole('button', {name: 'Xác nhận'}));
    expect(onSubmit).toHaveBeenCalledWith(97, {type: 'Bool', value: false}, expect.any(Number), false);
    view.rerender(modal({...probe, probeId: 98, payload: {type: 'PairOdds', rank: 11}}));
    expect(screen.getByText(/chia ngẫu nhiên/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', {name: 'Trên 50%'}));
    fireEvent.click(screen.getByRole('button', {name: 'Xác nhận'}));
    expect(onSubmit).toHaveBeenCalledWith(98, {type: 'Bool', value: true}, expect.any(Number), false);
  });

  it('submits zero only when the player explicitly chooses no suits left', () => {
    const probe: ProbeInstance = {
      probeId: 78, kind: 'MissingSuitRecall', firedAtEventSeq: 50,
      lastRelevantEventSeq: 48, playedCardsAtFire: 40, window: 'TrickBoundary',
      payload: { type: 'MissingSuit', rank: 12, polarity: 'Unseen' }, timeoutMs: 7000,
    };
    const onSubmit = vi.fn();
    render(<MemoryProbeModal probe={probe} memoryLevel={1} assistanceMode="CombatStandard"
      timerPolicy={{ type: 'UntimedPractice' }} strictBlindProbeHand={false} onSubmit={onSubmit} />);
    const confirm = screen.getByRole('button', { name: /Xác nhận/i });
    expect(confirm).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: /Bích/i }));
    fireEvent.click(screen.getByRole('button', { name: 'Không còn lá nào' }));
    expect(screen.getByRole('button', { name: /Bích/i })).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(confirm);
    expect(onSubmit).toHaveBeenCalledWith(78, { type: 'SuitMask', suitMask: 0 }, expect.any(Number), false);
  });

  it('accepts exactly two remaining players including the human seat', () => {
    const probe: ProbeInstance = {
      probeId: 99, kind: 'FinishRecall', firedAtEventSeq: 54,
      lastRelevantEventSeq: 50, playedCardsAtFire: 43, window: 'TrickBoundary',
      payload: { type: 'RemainingPlayers' }, timeoutMs: 7000,
    };
    const onSubmit = vi.fn();
    render(<MemoryProbeModal probe={probe} memoryLevel={2} assistanceMode="CombatStandard"
      timerPolicy={{ type: 'UntimedPractice' }} strictBlindProbeHand={false} onSubmit={onSubmit} />);
    const confirm = screen.getByRole('button', { name: /Xác nhận/i });
    fireEvent.click(screen.getByRole('button', { name: 'Bạn' }));
    expect(confirm).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'An' }));
    fireEvent.click(confirm);
    expect(onSubmit.mock.calls[0]?.[1]).toEqual({ type: 'SeatMask', seatMask: 9 });
  });

  it('supports TrickSequenceReconstruction ordered chip assembly in Level 5 probes', () => {
    const probe: ProbeInstance = {
      probeId: 88,
      kind: 'TrickSequenceReconstruction',
      firedAtEventSeq: 12,
      lastRelevantEventSeq: 10,
      playedCardsAtFire: 16,
      window: 'TrickBoundary',
      payload: {
        type: 'TrickSequence',
        trickIndex: 2,
        candidateChips: [
          { type: 'Pass', eventSeq: 11, player: 2 },
          {
            type: 'Play',
            eventSeq: 10,
            player: 1,
            combo: { kind: { type: 'Single' }, mask: 1, highCard: 0 },
            isCut: false,
          },
        ],
      },
      timeoutMs: 12000,
    };
    const onSubmit = vi.fn();

    render(
      <MemoryProbeModal
        probe={probe}
        memoryLevel={5}
        assistanceMode="CombatStandard"
        timerPolicy={{ type: 'UntimedPractice' }}
        strictBlindProbeHand={false}
        onSubmit={onSubmit}
      />,
    );

    const submitBtn = screen.getByRole('button', { name: /Xác nhận/i });
    expect(submitBtn).toBeDisabled();

    fireEvent.click(screen.getByRole('button', { name: /Đan: Cóc/i }));
    fireEvent.click(screen.getByRole('button', { name: /Chương: Bỏ lượt/i }));

    expect(submitBtn).not.toBeDisabled();
    fireEvent.click(submitBtn);
    expect(onSubmit.mock.calls[0]?.[1]).toEqual({
      type: 'OrderedTrickSteps',
      indices: [1, 0],
    });
  });

  it('compares both modes without rewriting legacy scores', () => {
    const report = {
      ...SAMPLE_FORENSIC_REPORT, rawAccuracyPct: 100, latencyWeightedScore: 50,
      grade: 'D' as const,
      probeAudits: SAMPLE_FORENSIC_REPORT.probeAudits.map(a => ({
        ...a, accuracyRatio: 1, responseLatencyMs: 13678, weightedScore: 0.5,
      })),
    };
    render(<ForensicLab report={report} />);
    expect(screen.getByText(/Tự do được 100.*Đếm giờ được 85/)).toBeTruthy();
    expect(screen.getByText('50.0')).toBeTruthy();
    expect(report.grade).toBe('D');
  });

  it('renders 52-card Forensic Matrix and 6-class error taxonomy in ForensicLab', () => {
    render(<ForensicLab report={SAMPLE_FORENSIC_REPORT} />);

    const matrix = screen.getByTestId('forensic-52-matrix');
    expect(matrix.querySelectorAll('.matrix-card-cell')).toHaveLength(52);
    expect(screen.getByText('Sáu nhóm lỗi trí nhớ')).toBeInTheDocument();
    expect(screen.getByText(/Độ bền trí nhớ/i)).toBeInTheDocument();
  });

  it('displays 5 Memory Levels with Master AI invariance guarantee in DrillsAndRulesPanel', () => {
    const onChangeLevel = vi.fn();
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
        wasmReady={false}
        onChangeMemoryLevel={onChangeLevel}
        onChangeAssistanceMode={vi.fn()}
        onChangeCadence={vi.fn()}
        onChangeTimerPolicy={vi.fn()}
        onChangeStrictBlindHand={vi.fn()}
        onChangeRuleConfig={vi.fn()}
        onChangeAiBudget={vi.fn()}
        onLaunchDrill={vi.fn()}
      />,
    );

    expect(
      screen.getByText(/Master AI: 100% Locked \(Zero Nerf\)/i),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /L5 · Ước lượng rủi ro/i }));
    expect(onChangeLevel).toHaveBeenCalledWith(5);
  });

  it('supports Arena UI preview card selection and keyboard shortcuts (S, Esc, Space)', async () => {
    await act(async () => { render(<App />); });

    fireEvent.click(screen.getByRole('button', { name: /Xem thử tay bài/i }));
    const card3Spades = screen.getByRole('button', { name: /3 Bích/i });
    fireEvent.click(card3Spades);
    expect(card3Spades).toHaveAttribute('aria-pressed', 'true');

    fireEvent.keyDown(window, { key: 's' });
    expect(screen.getByRole('button', { name: /Xếp bài \(Chất\)/i })).toBeInTheDocument();

    fireEvent.keyDown(window, { code: 'Space' });
    expect(screen.getByText(/Chế độ UI Preview chưa nối WASM/i)).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.getByRole('button', { name: /3 Bích/i })).toHaveAttribute(
      'aria-pressed',
      'false',
    );
  });
});
