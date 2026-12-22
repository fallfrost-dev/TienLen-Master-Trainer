import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  createCombatHudContract,
  DEFAULT_RULE_CONFIG,
  HumanTableSnapshot,
  ProbeInstance,
  PublicEvent,
} from '../types/protocol.ts';
import { useEngineBridge } from '../workers/useEngineBridge.ts';

class MockWorker {
  static instances: MockWorker[] = [];
  onmessage: ((ev: MessageEvent) => void) | null = null;
  posted: unknown[] = [];

  constructor(_url: URL, _opts?: WorkerOptions) {
    MockWorker.instances.push(this);
  }

  postMessage(msg: unknown) {
    this.posted.push(msg);
  }

  emit(data: unknown) {
    this.onmessage?.({ data } as MessageEvent);
  }

  terminate() {}
}

describe('useEngineBridge Worker State Machine', () => {
  const origWorker = globalThis.Worker;
  const botTurnSnapshot: HumanTableSnapshot = {
    humanSeat: 0,
    myHand: 0b111,
    public: {
      config: DEFAULT_RULE_CONFIG,
      isFirstGame: true,
      startingPlayer: 0,
      currentTurn: 1,
      phase: 'Playing',
      handCounts: [12, 13, 13, 13],
      finishedOrder: [],
      playedCardsMask: 1,
      currentTrick: null,
      publicScoresDelta: [0, 0, 0, 0],
      eventHistory: [],
    },
    legalActions: [],
    hudContract: createCombatHudContract('CombatStandard'),
    engineStatus: 'ProbeActive',
    roundScores: null,
    fullDealHands: null,
  };

  const probe: ProbeInstance = {
    probeId: 9,
    kind: 'MissingSuitRecall',
    firedAtEventSeq: 4,
    lastRelevantEventSeq: 3,
    playedCardsAtFire: 4,
    window: 'TrickBoundary',
    payload: { type: 'MissingSuit', rank: 12, polarity: 'Unseen' },
    timeoutMs: 7000,
  };


  beforeEach(() => {
    MockWorker.instances = [];
    globalThis.Worker = MockWorker as unknown as typeof Worker;
  });

  afterEach(() => {
    vi.useRealTimers();
    globalThis.Worker = origWorker;
  });

  it('resumes Active status and dispatches REQUEST_AI_VIEW after PROBE_RECORDED', () => {
    const { result } = renderHook(() => useEngineBridge('Master450'));
    expect(MockWorker.instances).toHaveLength(2);
    const tableWorker = MockWorker.instances[0]!;
    const aiWorker = MockWorker.instances[1]!;

    act(() => {
      tableWorker.emit({ type: 'READY', version: 'test' });
      aiWorker.emit({ type: 'READY', version: 'test' });
    });

    act(() => {
      tableWorker.emit({ type: 'TABLE_SNAPSHOT', snapshot: botTurnSnapshot });
    });
    // While ProbeActive, no bot turn should be requested
    expect(
      tableWorker.posted.some(
        (m) => (m as { type?: string }).type === 'REQUEST_AI_VIEW',
      ),
    ).toBe(false);

    act(() => {
      tableWorker.emit({ type: 'PROBE_TRIGGERED', probe });
    });
    expect(result.current.activeProbe?.probeId).toBe(9);
    expect(result.current.snapshot?.engineStatus).toBe('ProbeActive');

    act(() => {
      tableWorker.emit({ type: 'PROBE_RECORDED', probeId: 9, latencyMs: 1150 });
    });

    expect(result.current.activeProbe).toBeNull();
    expect(result.current.snapshot?.engineStatus).toBe('Active');
    expect(
      tableWorker.posted.some(
        (m) =>
          (m as { type?: string; seat?: number }).type === 'REQUEST_AI_VIEW' &&
          (m as { seat?: number }).seat === 1,
      ),
    ).toBe(true);
  });

  const events: PublicEvent[] = [
    { type: 'ComboPlayed', player: 1, isCut: false,
      combo: { kind: { type: 'Single' }, mask: 8, highCard: 3 } },
    { type: 'Passed', player: 2 },
    { type: 'Passed', player: 3 },
    { type: 'TrickWon', trickWinner: 1, nextLeader: 1 },
  ];

  function emitTurns(status: HumanTableSnapshot['engineStatus']) {
    const table = MockWorker.instances[0]!;
    for (const count of [1, 2, 4]) {
      table.emit({ type: 'TABLE_SNAPSHOT', snapshot: {
        ...botTurnSnapshot,
        engineStatus: count === 4 ? status : 'Active',
        public: { ...botTurnSnapshot.public, currentTurn: count === 4 ? 0 : count + 1,
          eventHistory: events.slice(0, count) },
        legalActions: [{ type: 'Pass' }],
      } });
    }
  }

  it('holds each batched action through the trick boundary, then accepts one submission', () => {
    vi.useFakeTimers();
    const { result } = renderHook(() => useEngineBridge('Master450'));
    const table = MockWorker.instances[0]!;
    act(() => emitTurns('Active'));
    for (const event of events.slice(0, 3)) {
      expect(result.current.playback).toEqual(event);
      expect(result.current.inputLocked).toBe(true);
      act(() => {
        result.current.submitHumanAction({ type: 'Pass' });
        vi.advanceTimersByTime(1999);
      });
      expect(result.current.playback).toEqual(event);
      act(() => { vi.advanceTimersByTime(80); });
    }
    expect(result.current.inputLocked).toBe(false);
    act(() => {
      result.current.submitHumanAction({ type: 'Pass' });
      result.current.submitHumanAction({ type: 'Pass' });
    });
    expect(table.posted.filter(m => (m as {type:string}).type === 'SUBMIT_HUMAN_ACTION')).toHaveLength(1);
    expect(table.posted).toContainEqual(expect.objectContaining({budgetMs: 450}));
  });

  it('pauses on pagehide, gates the probe, and drops old round messages', () => {
    vi.useFakeTimers();
    const { result } = renderHook(() => useEngineBridge('Master450', 500));
    const table = MockWorker.instances[0]!;
    act(() => {
      emitTurns('ProbeActive');
      table.emit({ type: 'PROBE_TRIGGERED', probe });
    });
    act(() => { window.dispatchEvent(new Event('pagehide')); });
    act(() => { vi.advanceTimersByTime(10000); });
    expect(result.current.playback).toEqual(events[0]);
    act(() => { window.dispatchEvent(new Event('pageshow')); });
    for (let i = 0; i < 3; i++) {
      expect(result.current.activeProbe).toBeNull();
      act(() => { vi.advanceTimersByTime(580); });
    }
    expect(result.current.activeProbe).toEqual(probe);
    act(() => {
      result.current.startRound({ seed: 1, ruleConfig: DEFAULT_RULE_CONFIG,
        memoryLevel: 2, assistanceMode: 'CombatStandard', cadence: 'Standard',
        timerPolicy: { type: 'StrictTimed', autoSubmitOnExpire: true } });
      table.emit({ type: 'PROBE_TRIGGERED', roundToken: 0, probe });
      emitTurns('Terminal');
    });
    expect(result.current.snapshot).toBeNull();
    expect(result.current.activeProbe).toBeNull();
    expect(result.current.playback).toBeNull();
  });

  it('waits for the final visible turn before publishing a report', () => {
    vi.useFakeTimers();
    const { result, rerender } = renderHook((show) => useEngineBridge('Master450', 500, show),
      { initialProps: true });
    act(() => {
      emitTurns('Terminal');
      MockWorker.instances[0]!.emit({ type: 'ROUND_TERMINAL', forensicReport: { matchSeed: 5 } });
    });
    for (let i = 0; i < 3; i++) {
      expect(result.current.forensicReport).toBeNull();
      act(() => { vi.advanceTimersByTime(580); });
    }
    expect(result.current.forensicReport?.matchSeed).toBe(5);
    rerender(false);
    expect(result.current.forensicReport?.matchSeed).toBe(5);
  });

  it('requires the actual landing and collection acknowledgements, ignoring stale ones', () => {
    vi.useFakeTimers();
    const { result } = renderHook(() => useEngineBridge('Master450', 2000, true, true));
    const table = MockWorker.instances[0]!;
    act(() => emitTurns('Terminal'));
    expect(result.current.phase).toBe('deal');
    const stale = result.current.finishMotion;
    act(stale);
    expect(result.current.phase).toBe('enter');
    act(() => {
      stale();
      vi.advanceTimersByTime(4000);
    });
    expect(result.current.phase).toBe('enter');
    expect(result.current.inputLocked).toBe(true);
    act(result.current.finishMotion);
    act(() => { vi.advanceTimersByTime(1999); });
    expect(result.current.playback).toEqual(events[0]);
    act(() => { vi.advanceTimersByTime(60); });
    for (const event of events.slice(1,3)) {
      expect(result.current.playback).toEqual(event);
      act(result.current.finishMotion);
      act(() => { vi.advanceTimersByTime(2080); });
    }
    act(() => { table.emit({ type:'ROUND_TERMINAL', forensicReport: { matchSeed: 7 } }); });
    expect(result.current.phase).toBe('collect');
    expect(result.current.forensicReport).toBeNull();
    act(result.current.finishMotion);
    expect(result.current.forensicReport?.matchSeed).toBe(7);
  });

  it('keeps public prefixes distinct and collects a standalone TrickWon after a silent window', () => {
    vi.useFakeTimers();
    const { result } = renderHook(() => useEngineBridge('Master450', 500, true, true));
    const table = MockWorker.instances[0]!;
    const emit = (count: number) => table.emit({ type: 'TABLE_SNAPSHOT', snapshot: {
      ...botTurnSnapshot, public: { ...botTurnSnapshot.public, eventHistory: events.slice(0, count) },
    } });
    act(() => { emit(0); emit(3); emit(4); });
    expect(result.current.snapshot?.public.eventHistory).toEqual([]);
    act(result.current.finishMotion);
    for (let i = 1; i <= 3; i++) {
      expect(result.current.phase).toBe('enter');
      expect(result.current.snapshot?.public.eventHistory).toEqual(events.slice(0, i));
      act(result.current.finishMotion);
      act(() => { vi.advanceTimersByTime(580); });
    }
    expect(result.current.phase).toBe('collect');
    expect(result.current.snapshot?.public.eventHistory).toEqual(events.slice(0, 3));
    act(result.current.finishMotion);
    expect(result.current.phase).toBeUndefined();
    expect(result.current.snapshot?.public.eventHistory).toEqual(events);
  });
});
