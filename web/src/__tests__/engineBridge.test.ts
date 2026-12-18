import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  createCombatHudContract,
  DEFAULT_RULE_CONFIG,
  HumanTableSnapshot,
  ProbeInstance,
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

  beforeEach(() => {
    MockWorker.instances = [];
    globalThis.Worker = MockWorker as unknown as typeof Worker;
  });

  afterEach(() => {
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
});
