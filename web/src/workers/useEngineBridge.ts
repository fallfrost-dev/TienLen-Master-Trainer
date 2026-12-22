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
  ProbeAnswer,
  ProbeCadence,
  ProbeInstance,
  RuleConfig,
  PublicEvent,
  TableWorkerResponse,
  TimerPolicy,
} from '../types/protocol.ts';
import { makeCardId, maskFromCards } from '../utils/cards.ts';

export type WasmRuntimeStatus = 'loading' | 'ready' | 'unavailable';

export type TurnEvent = Extract<PublicEvent, { type: 'ComboPlayed' | 'Passed' }>;
export type MotionPhase = 'deal' | 'enter' | 'hold' | 'collect';
interface Frame {
  event: TurnEvent | null;
  phase: MotionPhase;
  snapshot: HumanTableSnapshot;
}

function maskedCut(snap: HumanTableSnapshot) {
  return snap.public.phase === 'Playing' &&
    snap.public.currentTrick?.lastPlayer === snap.public.currentTurn;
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
  queue: Frame[];
  review?: Extract<TableWorkerResponse,{type:'REVIEW'}>;
  baseline?:number;
  roundToken: number;
  submitting: boolean;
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

export function useEngineBridge(
  budgetPreset: AiBudgetPreset, playbackMs = 2000, arenaVisible = true, motion = false,
) {
  const tableWorkerRef = useRef<Worker | null>(null);
  const aiWorkerRef = useRef<Worker | null>(null);
  const budgetMsRef = useRef<number>(AI_BUDGET_MS[budgetPreset]);
  budgetMsRef.current = AI_BUDGET_MS[budgetPreset];

  const activeRoundTokenRef = useRef<number>(0);
  const latestSnapshotRef = useRef<HumanTableSnapshot | null>(null);
  const submitted = useRef(false);
  const [foreground, setForeground] = useState(!document.hidden);
  const pendingBenchmarkResolversRef = useRef<
    Map<
      string,
      (res: { stats: AiSearchStats; elapsedMs: number } | Error) => void
    >
  >(new Map());

  const restoring = useRef(false);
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
    queue: [],
    roundToken: 0,
    submitting: false,
    benchmarkRunning: false,
    benchmarkReport: null,
  });

  const motionEnabled = useRef(motion);
  motionEnabled.current = motion;
  const frame = state.queue[0];
  // The actual last Animation.finished resolves this phase. Stale promises
  // cannot consume a new round, a new action or a subsequent phase.
  const finishMotion = useCallback(() => {
    if (!frame || frame.phase === 'hold') return;
    setState(prev => prev.queue[0] !== frame ? prev : {
      ...prev, queue: frame.phase === 'enter'
        ? [{ ...frame, phase: 'hold' }, ...prev.queue.slice(1)]
        : prev.queue.slice(1),
    });
  }, [frame]);
  useEffect(() => {
    if (!motion) finishMotion();
  }, [motion, finishMotion]);
  const suspended = useRef(document.hidden);
  const visible = foreground && arenaVisible;
  useEffect(() => {
    const hide = () => { suspended.current = true; setForeground(false); };
    const show = () => { suspended.current = document.hidden; setForeground(!document.hidden); };
    document.addEventListener('visibilitychange', show);
    document.addEventListener('freeze', hide);
    document.addEventListener('resume', show);
    window.addEventListener('pagehide', hide);
    window.addEventListener('pageshow', show);
    return () => {
      document.removeEventListener('visibilitychange', show);
      document.removeEventListener('freeze', hide);
      document.removeEventListener('resume', show);
      window.removeEventListener('pagehide', hide);
      window.removeEventListener('pageshow', show);
    };
  }, []);

  // Start after React commits the head, never when a worker posts it.
  // A suspended frame clock must not consume the remaining reading time.
  useEffect(() => {
    if (!frame || frame.phase !== 'hold' || !visible) return;
    // Leave a paint opportunity after the landing commit. Use wall time
    // sampled inside rAF, not its timestamp from before a slow render.
    let painted = false;
    let last: number | undefined;
    let elapsed = 0;
    let raf: number;
    const tick = () => {
      const now = performance.now();
      if (!painted || document.hidden || suspended.current) {
        painted = !document.hidden && !suspended.current;
        elapsed = 0;
        last = undefined;
        raf = requestAnimationFrame(tick);
        return;
      }
      if (last !== undefined && now - last < 250) {
        elapsed += now - last;
      }
      last = now;
      if (elapsed >= playbackMs) {
        setState(prev => prev.queue[0] === frame
          ? { ...prev, queue: prev.queue.slice(1) }
          : prev);
      } else {
        raf = requestAnimationFrame(tick);
      }
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [frame, visible, playbackMs]);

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
        (snap.public.currentTurn === snap.humanSeat && !maskedCut(snap))
      ) {
        return;
      }
      const seat = snap.public.currentTurn;
      const roundToken = activeRoundTokenRef.current;
      const requestId = `bot-${roundToken}-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
      tableWorker.postMessage({
        type: 'REQUEST_AI_VIEW', requestId, seat,
        masked: maskedCut(snap), budgetMs: budgetMsRef.current,
      });
    };

    tableWorker.onmessage = (event: MessageEvent<TableWorkerResponse>) => {
      const msg = event.data;
      if (msg.type !== 'READY' && msg.type !== 'WASM_UNAVAILABLE' &&
          (msg.roundToken ?? 0) !== activeRoundTokenRef.current) return;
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
          const snapshot = msg.snapshot;
          if (restoring.current) {
            latestSnapshotRef.current = snapshot;
            restoring.current = false;
          }
          const offset = latestSnapshotRef.current?.public.eventHistory.length ?? 0;
          const frames: Frame[] = [];
          const animate = motionEnabled.current;
          if (animate && !latestSnapshotRef.current && snapshot.engineStatus !== 'Terminal') {
            frames.push({ event: null, phase: 'deal',
              snapshot: { ...snapshot, public: { ...snapshot.public, eventHistory: [] } } });
          }
          const updates = snapshot.public.eventHistory.slice(offset);
          // Limit each presentation to its public prefix. TrickWon may arrive
          // without a player action, after a silent cut-window decision.
          const history = snapshot.public.eventHistory;
          const through = (end: number): HumanTableSnapshot => ({
            ...snapshot, public: { ...snapshot.public, eventHistory: history.slice(0, end) },
          });
          for (const [index, event] of updates.entries()) {
            if (event.type === 'ComboPlayed' || event.type === 'Passed') {
              frames.push({ event, snapshot: through(offset + index + 1), phase: animate ? 'enter' : 'hold' });
            } else if (animate && event.type === 'TrickWon') {
              frames.push({ event: null, snapshot: through(offset + index), phase: 'collect' });
            }
          }
          if (animate && snapshot.public.phase === 'Terminal' &&
              latestSnapshotRef.current?.public.phase !== 'Terminal' &&
              !updates.some(e => e.type === 'TrickWon') && history.some(e => e.type === 'ComboPlayed')) {
            frames.push({ event: null, snapshot, phase: 'collect' });
          }
          latestSnapshotRef.current = snapshot;
          submitted.current = false;
          setState(prev => ({
            ...prev, snapshot, queue: prev.queue.concat(frames),
            submitting: false, lastError: null,
          }));
          dispatchBotTurnIfNeeded(snapshot);
          break;
        }
        case 'PROBE_TRIGGERED':
          setState(prev => ({ ...prev, activeProbe: msg.probe, lastProbeAck: null }));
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
        case 'REVIEW':
          setState(prev=>({...prev, review:msg}));
          break;
        case 'ROUND_TERMINAL':
          setState((prev) => ({
            ...prev,
            activeProbe: null,
            forensicReport: msg.forensicReport,
            roundScores: msg.roundScores,
          }));
          break;
        case 'ERROR':
          submitted.current = false;
          setState(prev => ({ ...prev, submitting: false, lastError: msg.message }));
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
          }
          setState((prev) => ({ ...prev, lastError: msg.message }));
          break;
      }
    };

    const { port1, port2 } = new MessageChannel();
    tableWorker.postMessage({ type: 'INIT_WASM', wasmUrl, port: port1 }, [port1]);
    aiWorker.postMessage({ type: 'INIT_WASM', wasmUrl, port: port2, touch:navigator.maxTouchPoints>0 }, [port2]);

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
      behavior?:import('../utils/behavior.ts').PlayerBehaviorProfile;
      arena?:boolean;
      tacticalErrors?:number[];
      tacticalBalance?: boolean[];
      exactRecall?: boolean;
      cadence: ProbeCadence;
      timerPolicy: TimerPolicy;
      drillArchetype?: DrillArchetype;
      userProfile?: import('../types/protocol.ts').UserMemoryProfile;
    }) => {
      if (!tableWorkerRef.current) return;
      activeRoundTokenRef.current += 1;
      restoring.current = false;
      latestSnapshotRef.current = null;
      const roundToken = activeRoundTokenRef.current;
      submitted.current = false;
      setState((prev) => ({
        ...prev,
        activeProbe: null,
        lastProbeAck: null,
        forensicReport: null,
        roundScores: null,
        lastError: null,
        roundToken, snapshot: null, queue: [], submitting: false, review:undefined, baseline:undefined,
      }));
      tableWorkerRef.current.postMessage({
        type: 'START_ROUND', roundToken,
        ...params,
        humanSeat: 0,
        isFirstGame: true,
      });
    },
    [],
  );

  const snapshot = frame?.snapshot ?? state.snapshot;
  const inputLocked = !!frame || state.submitting || !visible || !!state.activeProbe ||
    (!!snapshot && (snapshot.engineStatus !== 'Active' || maskedCut(snapshot) ||
      snapshot.public.currentTurn !== snapshot.humanSeat || !snapshot.legalActions.length));

  const submitHumanAction = useCallback((action: Action) => {
    if (!tableWorkerRef.current || inputLocked || !snapshot || submitted.current ||
        snapshot !== latestSnapshotRef.current) return;
    submitted.current = true;
    setState(prev => ({ ...prev, submitting: true }));
    tableWorkerRef.current.postMessage({
      type: 'SUBMIT_HUMAN_ACTION',
      action,
      nowMs: Math.round(performance.now()),
    });
  }, [inputLocked, snapshot]);

  const submitProbeAnswer = useCallback(
    (
      probeId: number,
      answer: ProbeAnswer | null,
      latencyMs: number,
      timedOut: boolean,
    ) => {
      if (!tableWorkerRef.current || frame || !visible ||
          state.roundToken !== activeRoundTokenRef.current ||
          state.activeProbe?.probeId !== probeId) return;
      tableWorkerRef.current.postMessage({
        type: 'SUBMIT_PROBE_ANSWER',
        probeId,
        answer,
        latencyMs,
        timedOut,
      });
    },
    [frame, visible, state.roundToken, state.activeProbe],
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
    snapshot,
    playback: frame?.event ?? null,
    phase: frame?.phase,
    finishMotion,
    visible,
    inputLocked,
    activeProbe: frame || !arenaVisible ? null : state.activeProbe,
    forensicReport: frame ? null : state.forensicReport,
    roundScores: frame ? null : state.roundScores,
    replay(turnIndex:number,shuffle:boolean) {
      const roundToken=++activeRoundTokenRef.current;
      restoring.current=true;
      setState(prev=>({...prev,roundToken,baseline:prev.baseline ?? prev.roundScores?.[0],
        queue:[],snapshot:null,activeProbe:null,forensicReport:null,roundScores:null,submitting:true}));
      tableWorkerRef.current?.postMessage({type:'REPLAY',roundToken,turnIndex,
        seed:shuffle ? (crypto.getRandomValues(new Uint32Array(1))[0] || 1) : 0});
    },
    startRound,
    submitHumanAction,
    submitProbeAnswer,
    runDeviceBenchmark,
  };
}
