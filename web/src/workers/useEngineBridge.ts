import { useCallback, useEffect, useRef, useState } from 'react';
import {
  Action,
  AI_BUDGET_MS,
  AiBudgetPreset,
  AiSearchStats,
  AiView,
  AiWorkerResponse,
  AssistanceMode,
  BotArchetype,
  DEFAULT_RULE_CONFIG,
  DrillArchetype,
  HumanTableSnapshot,
  MatchForensicReport,
  MemoryErrorKind,
  MemoryLevel,
  PlayerId,
  ProbeAnswer,
  ProbeCadence,
  ProbeInstance,
  RuleConfig,
  TABLE_SEATS,
  TableWorkerResponse,
  TimerPolicy,
} from '../types/protocol.ts';
import { makeCardId, maskFromCards } from '../utils/cards.ts';

export type WasmRuntimeStatus = 'loading' | 'ready' | 'unavailable';

export interface AiTimingTelemetry {
  seat: PlayerId;
  style: BotArchetype;
  elapsedMs: number;
  iterations: number;
  determinizations: number;
  solverUsed: AiSearchStats['solverUsed'];
}

export interface BenchmarkRunSample {
  label: string;
  style: BotArchetype;
  budgetMs: number;
  elapsedMs: number;
  iterations: number;
  determinizations: number;
  solverUsed: AiSearchStats['solverUsed'];
}

export interface DeviceBenchmarkReport {
  budgetPreset: AiBudgetPreset;
  budgetMs: number;
  samples: BenchmarkRunSample[];
  meanElapsedMs: number;
  maxElapsedMs: number;
  meanIterations: number;
  ranAtIso: string;
}

export interface EngineBridgeState {
  tableWasmStatus: WasmRuntimeStatus;
  aiWasmStatus: WasmRuntimeStatus;
  wasmError: string | null;
  snapshot: HumanTableSnapshot | null;
  activeProbe: ProbeInstance | null;
  lastProbeAck: {
    probeId: number;
    latencyMs: number;
    immediateFeedback?: {
      isCorrect: boolean;
      expected: ProbeAnswer;
      primaryError: MemoryErrorKind | null;
    };
  } | null;
  forensicReport: MatchForensicReport | null;
  roundScores: [number, number, number, number] | null;
  lastError: string | null;
  recentBotTimings: AiTimingTelemetry[];
  benchmarkRunning: boolean;
  benchmarkReport: DeviceBenchmarkReport | null;
}

function resolveDefaultWasmUrl(): string {
  if (typeof document !== 'undefined' && document.baseURI) {
    return new URL('wasm/tienlen_wasm.wasm', document.baseURI).href;
  }
  return '/wasm/tienlen_wasm.wasm';
}

function buildPlayedDisjointMask(myHand: number[], targetPlayedCount: number): number {
  const handSet = new Set(myHand);
  const played: number[] = [];
  for (let cid = 0; cid < 52 && played.length < targetPlayedCount; cid++) {
    if (!handSet.has(cid)) {
      played.push(cid);
    }
  }
  return maskFromCards(played);
}

function buildBenchmarkPositions(): Array<{
  label: string;
  style: BotArchetype;
  view: AiView;
}> {
  const earlyHand = [
    makeCardId(0, 0),
    makeCardId(1, 1),
    makeCardId(2, 2),
    makeCardId(3, 0),
    makeCardId(4, 1),
    makeCardId(5, 3),
    makeCardId(6, 2),
    makeCardId(7, 0),
    makeCardId(8, 2),
    makeCardId(9, 1),
    makeCardId(10, 3),
    makeCardId(11, 0),
    makeCardId(12, 2),
  ];
  const midHand = [
    makeCardId(2, 0),
    makeCardId(4, 2),
    makeCardId(5, 0),
    makeCardId(6, 1),
    makeCardId(8, 3),
    makeCardId(10, 2),
    makeCardId(12, 1),
  ];
  const lateHand = [
    makeCardId(5, 1),
    makeCardId(7, 3),
    makeCardId(9, 2),
    makeCardId(11, 3),
  ];

  // 52 - (6 + 8 + 7 + 7) = 24 played cards
  const playedMidMask = buildPlayedDisjointMask(midHand, 24);
  // 52 - (4 + 3 + 5 + 4) = 36 played cards
  const playedLateMask = buildPlayedDisjointMask(lateHand, 36);

  const makeSingleLegal = (cards: number[]) =>
    cards.map((cid) => ({
      type: 'Play' as const,
      combo: {
        kind: { type: 'Single' as const },
        mask: maskFromCards([cid]),
        highCard: cid,
      },
    }));

  return [
    {
      label: 'Early 13-card (TempoAssassin)',
      style: 'TempoAssassin',
      view: {
        viewer: 1,
        myHand: maskFromCards(earlyHand),
        public: {
          config: DEFAULT_RULE_CONFIG,
          isFirstGame: true,
          startingPlayer: 1,
          currentTurn: 1,
          phase: 'Playing',
          handCounts: [13, 13, 13, 13],
          finishedOrder: [],
          playedCardsMask: 0,
          currentTrick: null,
          publicScoresDelta: [0, 0, 0, 0],
          eventHistory: [],
        },
        legalActions: makeSingleLegal(earlyHand),
      },
    },
    {
      label: 'Mid-game 7-card (ControlTrap)',
      style: 'ControlTrap',
      view: {
        viewer: 2,
        myHand: maskFromCards(midHand),
        public: {
          config: DEFAULT_RULE_CONFIG,
          isFirstGame: false,
          startingPlayer: 0,
          currentTurn: 2,
          phase: 'Playing',
          handCounts: [6, 8, 7, 7],
          finishedOrder: [],
          playedCardsMask: playedMidMask,
          currentTrick: null,
          publicScoresDelta: [0, 0, 0, 0],
          eventHistory: [],
        },
        legalActions: makeSingleLegal(midHand),
      },
    },
    {
      label: 'Late 4-card Endgame (PredatorEV)',
      style: 'PredatorEV',
      view: {
        viewer: 3,
        myHand: maskFromCards(lateHand),
        public: {
          config: DEFAULT_RULE_CONFIG,
          isFirstGame: false,
          startingPlayer: 3,
          currentTurn: 3,
          phase: 'Playing',
          handCounts: [4, 3, 5, 4],
          finishedOrder: [],
          playedCardsMask: playedLateMask,
          currentTrick: null,
          publicScoresDelta: [0, 0, 0, 0],
          eventHistory: [],
        },
        legalActions: makeSingleLegal(lateHand),
      },
    },
  ];
}

export function useEngineBridge(budgetPreset: AiBudgetPreset) {
  const tableWorkerRef = useRef<Worker | null>(null);
  const aiWorkerRef = useRef<Worker | null>(null);
  const budgetMsRef = useRef<number>(AI_BUDGET_MS[budgetPreset]);
  budgetMsRef.current = AI_BUDGET_MS[budgetPreset];

  const activeRoundTokenRef = useRef<number>(0);
  const latestSnapshotRef = useRef<HumanTableSnapshot | null>(null);
  const pendingBotSeatRef = useRef<
    Map<string, { seat: PlayerId; style: BotArchetype; roundToken: number }>
  >(new Map());
  const pendingBenchmarkResolversRef = useRef<
    Map<
      string,
      (res: { stats: AiSearchStats; elapsedMs: number } | Error) => void
    >
  >(new Map());

  const [state, setState] = useState<EngineBridgeState>({
    tableWasmStatus: typeof Worker === 'undefined' ? 'unavailable' : 'loading',
    aiWasmStatus: typeof Worker === 'undefined' ? 'unavailable' : 'loading',
    wasmError:
      typeof Worker === 'undefined'
        ? 'Web Workers unavailable in this environment.'
        : null,
    snapshot: null,
    activeProbe: null,
    lastProbeAck: null,
    forensicReport: null,
    roundScores: null,
    lastError: null,
    recentBotTimings: [],
    benchmarkRunning: false,
    benchmarkReport: null,
  });

  useEffect(() => {
    if (typeof Worker === 'undefined') {
      return;
    }

    const wasmUrl = resolveDefaultWasmUrl();
    const tableWorker = new Worker(
      new URL('./table.worker.ts', import.meta.url),
      { type: 'module' },
    );
    const aiWorker = new Worker(new URL('./ai.worker.ts', import.meta.url), {
      type: 'module',
    });

    tableWorkerRef.current = tableWorker;
    aiWorkerRef.current = aiWorker;

    const dispatchBotTurnIfNeeded = (snap: HumanTableSnapshot | null) => {
      if (
        !snap ||
        snap.engineStatus !== 'Active' ||
        snap.public.phase === 'Terminal' ||
        snap.public.currentTurn === snap.humanSeat
      ) {
        return;
      }
      const seat = snap.public.currentTurn;
      const roundToken = activeRoundTokenRef.current;
      const requestId = `bot-${roundToken}-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
      const style: BotArchetype = TABLE_SEATS[seat].archetype ?? 'PredatorEV';
      pendingBotSeatRef.current.set(requestId, { seat, style, roundToken });
      tableWorker.postMessage({
        type: 'REQUEST_AI_VIEW',
        requestId,
        seat,
        style,
      });
    };

    tableWorker.onmessage = (event: MessageEvent<TableWorkerResponse>) => {
      const msg = event.data;
      switch (msg.type) {
        case 'READY':
          setState((prev) => ({
            ...prev,
            tableWasmStatus: 'ready',
            wasmError: null,
          }));
          break;
        case 'WASM_UNAVAILABLE':
          setState((prev) => ({
            ...prev,
            tableWasmStatus: 'unavailable',
            wasmError: msg.error,
          }));
          break;
        case 'TABLE_SNAPSHOT': {
          latestSnapshotRef.current = msg.snapshot;
          setState((prev) => ({
            ...prev,
            snapshot: msg.snapshot,
            lastError: null,
          }));
          dispatchBotTurnIfNeeded(msg.snapshot);
          break;
        }
        case 'AI_VIEW_READY': {
          // Relay ONLY AiView to AiWorker (never GameState)
          const cleanView: AiView = msg.view;
          aiWorker.postMessage({
            type: 'CHOOSE_ACTION',
            requestId: msg.requestId,
            view: cleanView,
            budgetMs: budgetMsRef.current,
            style: msg.style,
          });
          break;
        }
        case 'PROBE_TRIGGERED':
          if (latestSnapshotRef.current) {
            latestSnapshotRef.current = {
              ...latestSnapshotRef.current,
              engineStatus: 'ProbeActive',
            };
          }
          setState((prev) => ({
            ...prev,
            snapshot: latestSnapshotRef.current ?? prev.snapshot,
            activeProbe: msg.probe,
            lastProbeAck: null,
          }));
          break;
        case 'PROBE_RECORDED': {
          const prevSnap = latestSnapshotRef.current;
          const resumedSnap: HumanTableSnapshot | null = prevSnap
            ? {
                ...prevSnap,
                engineStatus:
                  prevSnap.public.phase === 'Terminal' ? 'Terminal' : 'Active',
              }
            : null;
          latestSnapshotRef.current = resumedSnap;
          setState((prev) => ({
            ...prev,
            snapshot: resumedSnap ?? prev.snapshot,
            activeProbe: null,
            lastProbeAck: {
              probeId: msg.probeId,
              latencyMs: msg.latencyMs,
              immediateFeedback: msg.immediateFeedback,
            },
          }));
          dispatchBotTurnIfNeeded(resumedSnap);
          break;
        }
        case 'ROUND_TERMINAL':
          if (latestSnapshotRef.current) {
            latestSnapshotRef.current = {
              ...latestSnapshotRef.current,
              engineStatus: 'Terminal',
            };
          }
          setState((prev) => ({
            ...prev,
            snapshot: latestSnapshotRef.current ?? prev.snapshot,
            activeProbe: null,
            forensicReport: msg.forensicReport,
            roundScores: msg.roundScores,
          }));
          break;
        case 'ERROR':
          setState((prev) => ({ ...prev, lastError: msg.message }));
          break;
      }
    };

    aiWorker.onmessage = (event: MessageEvent<AiWorkerResponse>) => {
      const msg = event.data;
      switch (msg.type) {
        case 'READY':
          setState((prev) => ({ ...prev, aiWasmStatus: 'ready' }));
          break;
        case 'WASM_UNAVAILABLE':
          setState((prev) => ({
            ...prev,
            aiWasmStatus: 'unavailable',
            wasmError: prev.wasmError ?? msg.error,
          }));
          break;
        case 'ACTION_CHOSEN': {
          const benchResolver = pendingBenchmarkResolversRef.current.get(
            msg.requestId,
          );
          if (benchResolver) {
            pendingBenchmarkResolversRef.current.delete(msg.requestId);
            benchResolver({
              stats: msg.searchStats,
              elapsedMs: msg.searchStats.elapsedMs,
            });
            return;
          }

          const pending = pendingBotSeatRef.current.get(msg.requestId);
          pendingBotSeatRef.current.delete(msg.requestId);
          if (pending && pending.roundToken === activeRoundTokenRef.current) {
            const telemetry: AiTimingTelemetry = {
              seat: pending.seat,
              style: pending.style,
              elapsedMs: msg.searchStats.elapsedMs,
              iterations: msg.searchStats.iterations,
              determinizations: msg.searchStats.determinizations,
              solverUsed: msg.searchStats.solverUsed,
            };
            setState((prev) => ({
              ...prev,
              recentBotTimings: [telemetry, ...prev.recentBotTimings].slice(0, 30),
            }));
            tableWorker.postMessage({
              type: 'APPLY_BOT_ACTION',
              seat: pending.seat,
              action: msg.action,
              nowMs: Math.round(performance.now()),
              searchStats: msg.searchStats,
            });
          }
          break;
        }
        case 'ERROR':
          if (msg.requestId) {
            const benchResolver = pendingBenchmarkResolversRef.current.get(
              msg.requestId,
            );
            if (benchResolver) {
              pendingBenchmarkResolversRef.current.delete(msg.requestId);
              benchResolver(new Error(msg.message));
              return;
            }
            pendingBotSeatRef.current.delete(msg.requestId);
          }
          setState((prev) => ({ ...prev, lastError: msg.message }));
          break;
      }
    };

    tableWorker.postMessage({ type: 'INIT_WASM', wasmUrl });
    aiWorker.postMessage({ type: 'INIT_WASM', wasmUrl });

    return () => {
      tableWorker.terminate();
      aiWorker.terminate();
      tableWorkerRef.current = null;
      aiWorkerRef.current = null;
    };
  }, []);

  const startRound = useCallback(
    (params: {
      seed: number;
      ruleConfig: RuleConfig;
      memoryLevel: MemoryLevel;
      assistanceMode: AssistanceMode;
      cadence: ProbeCadence;
      timerPolicy: TimerPolicy;
      drillArchetype?: DrillArchetype;
      userProfile?: import('../types/protocol.ts').UserMemoryProfile;
    }) => {
      if (!tableWorkerRef.current) return;
      activeRoundTokenRef.current += 1;
      latestSnapshotRef.current = null;
      pendingBotSeatRef.current.clear();
      setState((prev) => ({
        ...prev,
        activeProbe: null,
        lastProbeAck: null,
        forensicReport: null,
        roundScores: null,
        lastError: null,
        recentBotTimings: [],
      }));
      tableWorkerRef.current.postMessage({
        type: 'START_ROUND',
        ...params,
        humanSeat: 0,
        isFirstGame: true,
      });
    },
    [],
  );

  const submitHumanAction = useCallback((action: Action) => {
    if (!tableWorkerRef.current) return;
    tableWorkerRef.current.postMessage({
      type: 'SUBMIT_HUMAN_ACTION',
      action,
      nowMs: Math.round(performance.now()),
    });
  }, []);

  const submitProbeAnswer = useCallback(
    (
      probeId: number,
      answer: ProbeAnswer | null,
      latencyMs: number,
      timedOut: boolean,
    ) => {
      if (!tableWorkerRef.current) return;
      tableWorkerRef.current.postMessage({
        type: 'SUBMIT_PROBE_ANSWER',
        probeId,
        answer,
        latencyMs,
        timedOut,
      });
    },
    [],
  );

  const runDeviceBenchmark = useCallback(
    async (targetBudget: AiBudgetPreset): Promise<DeviceBenchmarkReport | null> => {
      const aiWorker = aiWorkerRef.current;
      if (!aiWorker || state.aiWasmStatus !== 'ready') return null;

      setState((prev) => ({ ...prev, benchmarkRunning: true }));
      const budgetMs = AI_BUDGET_MS[targetBudget];
      const positions = buildBenchmarkPositions();
      const samples: BenchmarkRunSample[] = [];

      try {
        for (const pos of positions) {
          const requestId = `bench-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
          const t0 = performance.now();
          const result = await new Promise<{
            stats: AiSearchStats;
            elapsedMs: number;
          }>((resolve, reject) => {
            pendingBenchmarkResolversRef.current.set(requestId, (out) => {
              if (out instanceof Error) reject(out);
              else resolve(out);
            });
            aiWorker.postMessage({
              type: 'CHOOSE_ACTION',
              requestId,
              view: pos.view,
              budgetMs,
              style: pos.style,
            });
          });
          const wallMs = Math.max(1, Math.round(performance.now() - t0));
          samples.push({
            label: pos.label,
            style: pos.style,
            budgetMs,
            elapsedMs: Math.max(result.stats.elapsedMs || 0, wallMs),
            iterations: result.stats.iterations,
            determinizations: result.stats.determinizations,
            solverUsed: result.stats.solverUsed,
          });
        }

        const totalMs = samples.reduce((acc, s) => acc + s.elapsedMs, 0);
        const maxMs = samples.reduce((acc, s) => Math.max(acc, s.elapsedMs), 0);
        const totalIter = samples.reduce((acc, s) => acc + s.iterations, 0);
        const report: DeviceBenchmarkReport = {
          budgetPreset: targetBudget,
          budgetMs,
          samples,
          meanElapsedMs: Math.round(totalMs / samples.length),
          maxElapsedMs: maxMs,
          meanIterations: Math.round(totalIter / samples.length),
          ranAtIso: new Date().toISOString(),
        };
        setState((prev) => ({
          ...prev,
          benchmarkRunning: false,
          benchmarkReport: report,
        }));
        return report;
      } catch (err) {
        setState((prev) => ({
          ...prev,
          benchmarkRunning: false,
          lastError:
            err instanceof Error
              ? err.message
              : 'Lỗi khi chạy Mobile AI Benchmark.',
        }));
        return null;
      }
    },
    [state.aiWasmStatus],
  );

  return {
    ...state,
    startRound,
    submitHumanAction,
    submitProbeAnswer,
    runDeviceBenchmark,
  };
}
