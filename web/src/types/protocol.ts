/**
 * Authoritative Frontend TypeScript Protocol & Anti-Cheat Contract
 * Mirrors:
 *   - docs/RULES_SPEC.md (CardId, Combo, Action, RuleConfig, PublicObservation, AiView)
 *   - docs/MEMORY_TRAINING_SPEC.md (MemoryLevel 1..5, AssistanceMode, Probes, Forensics, Drills)
 */

// ============================================================================
// 1. Core Card, Bitmask & Rules Types (RULES_SPEC.md)
// ============================================================================

/** Integer card ID in 0..51 where cardId = rank * 4 + suit (3♠=0, 2♥=51). */
export type CardId = number;

/** Rank index 0..12 corresponding to 3,4,5,6,7,8,9,10,J,Q,K,A,2. */
export type Rank = 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12;

/** Suit index 0..3 corresponding to ♠(0), ♣(1), ♦(2), ♥(3). */
export type Suit = 0 | 1 | 2 | 3;

/** Seat index 0..3 rotating clockwise: 0=Human(Bottom), 1=Left, 2=Top, 3=Right. */
export type PlayerId = 0 | 1 | 2 | 3;

/**
 * 52-bit bitmask stored as a JS safe integer (0..4503599627370495 < Number.MAX_SAFE_INTEGER).
 * IMPORTANT: Always use BigInt-backed helpers in utils/cards.ts for bit operations (>31 bits).
 */
export type CardMask = number;

export const DECK_LEN = 52;
export const FULL_DECK_MASK: CardMask = 0x000f_ffff_ffff_ffff; // 4503599627370495
export const THREE_SPADES_BIT: CardMask = 1;
export const TWOS_MASK: CardMask = 0x000f_0000_0000_0000;
export const HIGH_TIER_MASK: CardMask = 0x000f_fff0_0000_0000; // Q,K,A,2
export const JACK_TO_TWO_MASK: CardMask = 0x000f_ffff_0000_0000; // J..2
export const MID_HIGH_MASK: CardMask = 0x000f_ffff_ff00_0000; // 9..2
export const LOW_TIER_MASK: CardMask = 0x0000_0000_00ff_ffff; // 3..8
export const RED_CARDS_MASK: CardMask = 0x000c_cccc_cccc_cccc; // ♦, ♥
export const BLACK_CARDS_MASK: CardMask = 0x0003_3333_3333_3333; // ♠, ♣

export type ComboKind =
  | { type: 'Single' }
  | { type: 'Pair' }
  | { type: 'Triple' }
  | { type: 'Quad' }
  | { type: 'Straight'; len: number } // len in 3..=12
  | { type: 'ConsecutivePairs'; numPairs: number }; // numPairs in 3..=6

export interface Combo {
  kind: ComboKind;
  mask: CardMask;
  highCard: CardId;
}

export type Action =
  | { type: 'Play'; combo: Combo }
  | { type: 'Pass' }
  | { type: 'DeclineCutWindow' };

export type GameMode = 'DemLa' | 'NhatNhiBaBet';

export interface PenaltyTable {
  black2: number; // default 3
  red2: number; // default 6
  threePairs: number; // default 6
  quad: number; // default 10
  fourPairs: number; // default 12
  fivePairs: number; // default 16
  sixPairs: number; // default 20
}

export interface RuleConfig {
  gameMode: GameMode;
  mustPlay3SpadesFirstGame: boolean;
  forbidEndingWith2: boolean;
  fourPairsNoTurnNeeded: boolean;
  enableToiTrang: boolean;
  toiTrangQuad3FirstGame: boolean;
  toiTrangSameColor: boolean;
  penalties: PenaltyTable;
}

export const DEFAULT_PENALTY_TABLE: PenaltyTable = {
  black2: 3,
  red2: 6,
  threePairs: 6,
  quad: 10,
  fourPairs: 12,
  fivePairs: 16,
  sixPairs: 20,
};

export const DEFAULT_RULE_CONFIG: RuleConfig = {
  gameMode: 'DemLa',
  mustPlay3SpadesFirstGame: true,
  forbidEndingWith2: false,
  fourPairsNoTurnNeeded: true,
  enableToiTrang: true,
  toiTrangQuad3FirstGame: false,
  toiTrangSameColor: false,
  penalties: { ...DEFAULT_PENALTY_TABLE },
};

export type ToiTrangKind =
  | 'SixConsecutivePairs'
  | 'FourTwos'
  | 'DragonStraight'
  | 'FiveConsecutivePairs'
  | 'SixPairs'
  | 'FourThreesFirstGame'
  | 'SameColor';

export interface PendingCut {
  currentVictim: PlayerId;
  currentCutter: PlayerId;
  accumulatedPenalty: number;
}

export type PublicPhase = 'Playing' | 'CutWindow' | 'Terminal';

export interface PublicTrickState {
  combo: Combo;
  lastPlayer: PlayerId;
  passedMask: number; // 4-bit mask (1 << seat)
  pendingCut: PendingCut | null;
  comboSeq: number;
}

export type PublicEvent =
  | { type: 'ComboPlayed'; player: PlayerId; combo: Combo; isCut: boolean }
  | { type: 'Passed'; player: PlayerId }
  | { type: 'CutSettled'; victim: PlayerId; cutter: PlayerId; amount: number }
  | { type: 'TrickWon'; trickWinner: PlayerId; nextLeader: PlayerId }
  | { type: 'PlayerFinished'; player: PlayerId; placement: 1 | 2 | 3 }
  | { type: 'ToiTrangWon'; winner: PlayerId; kind: ToiTrangKind; revealedHand: CardMask };

export interface PublicObservation {
  config: RuleConfig;
  isFirstGame: boolean;
  startingPlayer: PlayerId;
  currentTurn: PlayerId;
  phase: PublicPhase;
  handCounts: [number, number, number, number];
  finishedOrder: PlayerId[];
  playedCardsMask: CardMask;
  currentTrick: PublicTrickState | null;
  publicScoresDelta: [number, number, number, number];
  eventHistory: PublicEvent[];
}

/**
 * STRICT ANTI-CHEAT CONTRACT:
 * Contains ZERO bits from any opponent's private hand, ZERO RNG seeds, ZERO cut_declined_mask.
 */
export interface AiView {
  viewer: PlayerId;
  myHand: CardMask;
  public: PublicObservation;
  legalActions: Action[];
}

/**
 * Strips any accidental non-protocol fields before passing AiView into AiWorker / WASM.
 */
export function sanitizeAiView(raw: AiView): AiView {
  return {
    viewer: raw.viewer,
    myHand: raw.myHand,
    public: {
      config: raw.public.config,
      isFirstGame: raw.public.isFirstGame,
      startingPlayer: raw.public.startingPlayer,
      currentTurn: raw.public.currentTurn,
      phase: raw.public.phase,
      handCounts: [
        raw.public.handCounts[0],
        raw.public.handCounts[1],
        raw.public.handCounts[2],
        raw.public.handCounts[3],
      ],
      finishedOrder: [...raw.public.finishedOrder],
      playedCardsMask: raw.public.playedCardsMask,
      currentTrick: raw.public.currentTrick ? { ...raw.public.currentTrick } : null,
      publicScoresDelta: [
        raw.public.publicScoresDelta[0],
        raw.public.publicScoresDelta[1],
        raw.public.publicScoresDelta[2],
        raw.public.publicScoresDelta[3],
      ],
      eventHistory: [...raw.public.eventHistory],
    },
    legalActions: [...raw.legalActions],
  };
}

// ============================================================================
// 2. Memory Training, Probes, Forensics & Adaptive Drills (MEMORY_TRAINING_SPEC.md)
// ============================================================================

export type MemoryLevel = 1 | 2 | 3 | 4 | 5;

export interface LevelFocusSpec {
  level: MemoryLevel;
  title: string;
  subtitle: string;
  presenceMask: CardMask;
  exactSuitMask: CardMask;
  ownerAttributionMask: CardMask;
  enablesDeadCardInference: boolean;
  enablesPassInference: boolean;
  enablesSequenceReconstruction: boolean;
  difficultyWeight: number;
}

export const LEVEL_FOCUS_SPECS: Record<MemoryLevel, LevelFocusSpec> = {
  1: {
    level: 1,
    title: 'L1 · Foundation',
    subtitle: 'Đếm heo, A, K và Q còn ngoài tay bạn.',
    presenceMask: TWOS_MASK,
    exactSuitMask: TWOS_MASK,
    ownerAttributionMask: 0,
    enablesDeadCardInference: false,
    enablesPassInference: false,
    enablesSequenceReconstruction: false,
    difficultyWeight: 1.0,
  },
  2: {
    level: 2,
    title: 'L2 · Card Counter',
    subtitle: 'Đếm lá lớn hơn và nhận biết giá trị đã ra đủ bốn lá.',
    presenceMask: HIGH_TIER_MASK,
    exactSuitMask: HIGH_TIER_MASK,
    ownerAttributionMask: HIGH_TIER_MASK,
    enablesDeadCardInference: false,
    enablesPassInference: false,
    enablesSequenceReconstruction: false,
    difficultyWeight: 1.3,
  },
  3: {
    level: 3,
    title: 'L3 · Card Master',
    subtitle: 'Đọc đôi, sám, sảnh và xét khi chỉ còn tối đa hai bộ chặn.',
    presenceMask: MID_HIGH_MASK,
    exactSuitMask: JACK_TO_TWO_MASK,
    ownerAttributionMask: JACK_TO_TWO_MASK,
    enablesDeadCardInference: true,
    enablesPassInference: true,
    enablesSequenceReconstruction: false,
    difficultyWeight: 1.6,
  },
  4: {
    level: 4,
    title: 'L4 · Tactical Reader',
    subtitle: 'Đọc tín hiệu bỏ lượt và đánh giá nguy cơ có hàng.',
    presenceMask: FULL_DECK_MASK,
    exactSuitMask: FULL_DECK_MASK,
    ownerAttributionMask: JACK_TO_TWO_MASK,
    enablesDeadCardInference: true,
    enablesPassInference: true,
    enablesSequenceReconstruction: false,
    difficultyWeight: 2.0,
  },
  5: {
    level: 5,
    title: 'L5 · Grandmaster',
    subtitle: 'Chia bài ít lượt nhất và chọn nước đi theo thế bàn.',
    presenceMask: FULL_DECK_MASK,
    exactSuitMask: FULL_DECK_MASK,
    ownerAttributionMask: FULL_DECK_MASK,
    enablesDeadCardInference: true,
    enablesPassInference: true,
    enablesSequenceReconstruction: true,
    difficultyWeight: 2.5,
  },
};

export type AssistanceMode = 'CombatStandard' | 'CombatProBlind' | 'DrillFocused';
export type OpponentCardDisplay = 'PhysicalStackOnly' | 'BlankHiddenStack';
export type ProbeFeedbackTiming = 'DeferredPostMatch' | 'ImmediateCorrection';
export type ProbeCadence = 'Light' | 'Standard' | 'Intensive';

export type TimerPolicy =
  | { type: 'StrictTimed'; autoSubmitOnExpire: boolean }
  | { type: 'UntimedPractice' };

export interface CombatHudContract {
  showHudCardCounters: boolean;
  showPlayedCardLog: boolean;
  showLiveMemoryTracker: boolean;
  showCountHintBadges: boolean;
  showPassOrBombBadges: boolean;
  opponentDisplay: OpponentCardDisplay;
  trickClearDelayMs: number | null;
  strictBlindProbeHand: boolean;
  probeFeedback: ProbeFeedbackTiming;
}

/**
 * Enforces the No-Assistance Combat HUD invariants from MEMORY_TRAINING_SPEC.md §5 & §8.4.
 */
export function createCombatHudContract(
  mode: AssistanceMode,
  options?: {
    strictBlindProbeHand?: boolean;
    immediateCorrectionInDrill?: boolean;
    showCountersInDrill?: boolean;
  },
): CombatHudContract {
  if (mode === 'CombatStandard') {
    return {
      showHudCardCounters: false,
      showPlayedCardLog: false,
      showLiveMemoryTracker: false,
      showCountHintBadges: false,
      showPassOrBombBadges: false,
      opponentDisplay: 'PhysicalStackOnly',
      trickClearDelayMs: null,
      strictBlindProbeHand: false,
      probeFeedback: 'DeferredPostMatch',
    };
  }
  if (mode === 'CombatProBlind') {
    return {
      showHudCardCounters: false,
      showPlayedCardLog: false,
      showLiveMemoryTracker: false,
      showCountHintBadges: false,
      showPassOrBombBadges: false,
      opponentDisplay: 'BlankHiddenStack',
      trickClearDelayMs: 1200,
      strictBlindProbeHand: options?.strictBlindProbeHand ?? true,
      probeFeedback: 'DeferredPostMatch',
    };
  }
  return {
    showHudCardCounters: options?.showCountersInDrill ?? false,
    showPlayedCardLog: false,
    showLiveMemoryTracker: false,
    showCountHintBadges: false,
    showPassOrBombBadges: false,
    opponentDisplay: 'PhysicalStackOnly',
    trickClearDelayMs: null,
    strictBlindProbeHand: false,
    probeFeedback: options?.immediateCorrectionInDrill ? 'ImmediateCorrection' : 'DeferredPostMatch',
  };
}

export type TriggerWindow =
  | 'TrickBoundary'
  | 'HighImpactPlay'
  | 'PassWave'
  | 'HumanTurnAnchor';

export type ProbeKind =
  | 'FinishRecall'
  | 'MissingSuitRecall'
  | 'UnseenCountRecall'
  | 'BombAndCutHistory'
  | 'OwnerAttribution'
  | 'DeadCardInference'
  | 'PassSignalInference'
  | 'CardPresenceSet'
  | 'RelativeOrderPair'
  | 'TrickSequenceReconstruction';

export type QueryPolarity = 'Unseen' | 'Played';

export type TrickStep =
  | { type: 'Play'; eventSeq: number; player: PlayerId; combo: Combo; isCut: boolean }
  | { type: 'Pass'; eventSeq: number; player: PlayerId };

export type ProbePayload =
  | { type: 'Tactical'; code: number; prompt: string; options: string[] }
  | { type: 'FinishPlace'; placement: 1 | 2 }
  | { type: 'CanBeat'; target: Combo }
  | { type: 'PairOdds'; rank: Rank }
  | { type: 'RemainingPlayers' }
  | { type: 'MissingSuit'; rank: Rank; polarity: QueryPolarity }
  | { type: 'UnseenRankCount'; rank: Rank }
  | { type: 'OpponentCardCount'; seat: PlayerId }
  | { type: 'BombHistory'; askCutterSeat: boolean }
  | { type: 'OwnerAttribution'; cardId: CardId }
  | { type: 'DeadCardQuad'; rank: Rank }
  | { type: 'DeadCardStraight'; startRank: Rank; len: number }
  | { type: 'DeadCardConsecutivePairs'; startRank: Rank; numPairs: number }
  | { type: 'HighestUnseenBoss' }
  | { type: 'PassOnCombo'; trickIndex: number; facingCombo: Combo }
  | { type: 'CurrentTrickPassLock'; trickIndex: number }
  | { type: 'CardPresenceSet'; cards: [CardId, CardId, CardId, CardId] }
  | { type: 'RelativeOrderPair'; cardA: CardId; cardB: CardId }
  | { type: 'TrickSequence'; trickIndex: number; candidateChips: TrickStep[] };

export type ProbeAnswer =
  | { type: 'SuitMask'; suitMask: number } // ♠=1, ♣=2, ♦=4, ♥=8
  | { type: 'Count'; count: number }
  | { type: 'BombMaskAndSeat'; bombKindsMask: number; cutterSeat: PlayerId | null }
  | { type: 'Seat'; seat: PlayerId }
  | { type: 'SeatMask'; seatMask: number } // 4-bit mask (1 << seat)
  | { type: 'Bool'; value: boolean }
  | { type: 'CardId'; cardId: CardId }
  | { type: 'SubsetMask'; subsetMask: number } // 4-bit mask over presented cards
  | { type: 'EarlierCardChoice'; choice: 0 | 1 } // 0 = cardA, 1 = cardB
  | { type: 'OrderedTrickSteps'; indices: number[] };

export interface ProbeInstance {
  probeId: number;
  kind: ProbeKind;
  firedAtEventSeq: number;
  lastRelevantEventSeq: number;
  playedCardsAtFire: number;
  window: TriggerWindow;
  payload: ProbePayload;
  /** Sealed inside table.worker during Combat* modes until Terminal. */
  expected?: ProbeAnswer;
  timeoutMs: number;
}

export type MemoryErrorKind =
  | 'MissedPig'
  | 'SuitConfusion'
  | 'OwnerAttributionError'
  | 'OrderSequenceError'
  | 'PhantomCardRecall'
  | 'PassInferenceBlindness';

export const MEMORY_ERROR_ORDER: MemoryErrorKind[] = [
  'MissedPig',
  'SuitConfusion',
  'OwnerAttributionError',
  'OrderSequenceError',
  'PhantomCardRecall',
  'PassInferenceBlindness',
];

export type SuitConfusionDetail = 'SameColorRed' | 'SameColorBlack' | 'CrossColor';
export type PhantomDetail = 'FalseUnseen' | 'FalsePlayed' | 'TimedOutEmpty';
export type PhaseBucket = 'Early' | 'Mid' | 'Late';
export type LagBucket = 'Short' | 'Medium' | 'Long';
export type ForensicGrade = 'Unrated' | 'S+' | 'S' | 'A' | 'B' | 'C' | 'D';

export interface PhaseStats {
  probeCount: number;
  rawAccuracyPct: number;
  weightedScore: number;
  medianLatencyMs: number;
}

export interface ProbeAuditRecord {
  probe: ProbeInstance;
  userAnswer: ProbeAnswer | null;
  timedOut: boolean;
  responseLatencyMs: number;
  accuracyRatio: number;
  weightedScore: number;
  phaseBucket: PhaseBucket;
  lagBucket: LagBucket;
  primaryError: MemoryErrorKind | null;
  secondaryErrors: MemoryErrorKind[];
  suitDetail: SuitConfusionDetail | null;
  phantomDetail: PhantomDetail | null;
}

export interface TacticalBlindnessNote {
  eventSeq: number;
  trickIndex: number;
  relatedError: MemoryErrorKind;
  summary: string;
}

export interface MatchForensicReport {
  matchSeed: number;
  level: MemoryLevel;
  assistanceMode: AssistanceMode;
  rawAccuracyPct: number;
  latencyWeightedScore: number;
  medianLatencyMs: number;
  scoringMode?: TimerPolicy['type'];
  grade: ForensicGrade;
  /** Indexed in MEMORY_ERROR_ORDER (length 6). */
  errorCounts: [number, number, number, number, number, number];
  /** [SameColorRed, SameColorBlack, CrossColor] */
  suitConfusionBreakdown: [number, number, number];
  /** 4x4 [trueRelSeat][answeredRelSeat] */
  seatConfusionMatrix: [
    [number, number, number, number],
    [number, number, number, number],
    [number, number, number, number],
    [number, number, number, number],
  ];
  /** [Early, Mid, Late] */
  phaseScores: [PhaseStats | null, PhaseStats | null, PhaseStats | null];
  retentionDecayIndex: number | null;
  /** [Short, Medium, Long] */
  lagAccuracy: [number | null, number | null, number | null];
  probeAudits: ProbeAuditRecord[];
  /** Populated ONLY after PublicPhase::Terminal. */
  fullDealHands: [CardMask, CardMask, CardMask, CardMask] | null;
  tacticalBlindnessNotes: TacticalBlindnessNote[];
  eventHistory?: PublicEvent[];
}

export interface LevelMasteryStats {
  combatRounds: number;
  combatProbes: number;
  rollingWeightedScore: number;
  latePhaseScore: number;
}

export interface TacticalProgress {
  recent: Array<{code: number; score: number}>;
  balance: boolean[];
  errors: number[];
  attempts: number[];
}

export interface UserMemoryProfile {
  tactical?: TacticalProgress;
  totalMatches: number;
  totalProbes: number;
  /** EMA error rate [0..1] indexed by MEMORY_ERROR_ORDER. */
  errorEma: [number, number, number, number, number, number];
  /** [Low(3..8), Mid(9..10), High(J..A), Pig(2)] */
  rankTierErrorEma: [number, number, number, number];
  /** [Red(♦/♥), Black(♠/♣), CrossColor] */
  suitErrorEma: [number, number, number];
  /** Relative opponent seats 0..3 (1=Left, 2=Top, 3=Right) */
  relativeSeatErrorEma: [number, number, number, number];
  /** [Early, Mid, Late] */
  phaseErrorEma: [number, number, number];
  /** Per-level stats for L1..L5. */
  levelMastery: [
    LevelMasteryStats,
    LevelMasteryStats,
    LevelMasteryStats,
    LevelMasteryStats,
    LevelMasteryStats,
  ];
}

export type DrillArchetype =
  | 'PigWarfare'
  | 'SuitMirrorClash'
  | 'OwnerCrossfire'
  | 'MidRankStraightStorm'
  | 'PassTrapDiscipline'
  | 'EnduranceSequence';

export type BotArchetype = 'TempoAssassin' | 'ControlTrap' | 'PredatorEV';
export type AiBudgetPreset = 'Fast150' | 'Master450' | 'Deep1000';

export const AI_BUDGET_MS: Record<AiBudgetPreset, number> = {
  Fast150: 150,
  Master450: 450,
  Deep1000: 1000,
};

export interface SeatMetadata {
  seat: PlayerId;
  name: string;
  roleLabel: string;
  archetype?: BotArchetype;
}

export const TABLE_SEATS: Record<PlayerId, SeatMetadata> = {
  0: { seat: 0, name: 'You', roleLabel: 'Human' },
  1: { seat: 1, name: 'Đan', roleLabel: 'Left Seat', archetype: 'TempoAssassin' },
  2: { seat: 2, name: 'Chương', roleLabel: 'Top Seat', archetype: 'PredatorEV' },
  3: { seat: 3, name: 'An', roleLabel: 'Right Seat', archetype: 'ControlTrap' },
};

/**
 * Pure scoring helpers aligned with MEMORY_TRAINING_SPEC.md §6.3.
 */
export function computeLatencyWeightedScore(
  accuracyRatio: number,
  responseLatencyMs: number,
  timeoutMs: number,
  timedOutEmpty: boolean,
): number {
  if (timedOutEmpty || accuracyRatio <= 0) return 0;
  const clampedAcc = Math.max(0, Math.min(1, accuracyRatio));
  const tFast = timeoutMs * 0.3;
  if (responseLatencyMs <= tFast) return clampedAcc;
  const span = Math.max(1, timeoutMs - tFast);
  const ratio = Math.max(0, Math.min(1, (responseLatencyMs - tFast) / span));
  const speedFactor = 1.0 - 0.15 * ratio;
  return clampedAcc * speedFactor;
}

export function gradeForScore(score0To100: number): ForensicGrade {
  if (score0To100 >= 98) return 'S+';
  if (score0To100 >= 92) return 'S';
  if (score0To100 >= 85) return 'A';
  if (score0To100 >= 70) return 'B';
  if (score0To100 >= 55) return 'C';
  return 'D';
}

export function selectRecommendedDrill(profile: UserMemoryProfile): {
  worstError: MemoryErrorKind;
  archetype: DrillArchetype;
} {
  let worstIdx = 0;
  let worstVal = -1;
  for (let i = 0; i < 6; i++) {
    const v = profile.errorEma[i] ?? 0;
    if (v > worstVal) {
      worstVal = v;
      worstIdx = i;
    }
  }
  const worstError = MEMORY_ERROR_ORDER[worstIdx] ?? 'MissedPig';
  const map: Record<MemoryErrorKind, DrillArchetype> = {
    MissedPig: 'PigWarfare',
    SuitConfusion: 'SuitMirrorClash',
    OwnerAttributionError: 'OwnerCrossfire',
    PhantomCardRecall: 'MidRankStraightStorm',
    PassInferenceBlindness: 'PassTrapDiscipline',
    OrderSequenceError: 'EnduranceSequence',
  };
  return { worstError, archetype: map[worstError] };
}

// ============================================================================
// 3. Web Worker RPC Contracts (TableWorker & AiWorker)
// ============================================================================

export interface AiRootMoveEval {
  action: Action;
  visits: number;
  meanValue: number;
}

export interface AiSearchStats {
  iterations: number;
  determinizations: number;
  solverUsed: 'ISMCTS' | 'EndgameAlphaBeta' | 'EndgameMaxN' | 'ForcedWin';
  elapsedMs: number;
  rootTopMoves: AiRootMoveEval[];
}

export type AiWorkerRequest =
  | { type: 'INIT_WASM'; wasmUrl: string; touch?:boolean; port: MessagePort }
  | {
      type: 'CHOOSE_ACTION'; behavior?:import('../utils/behavior.ts').PlayerBehaviorProfile;
      requestId: string;
      /** STRICT: AiWorker receives ONLY sanitized AiView, never GameState or MemoryConfig. */
      view: AiView;
      budgetMs: number;
      style: BotArchetype;
    };

export type AiWorkerResponse =
  | { type: 'READY'; version: string }
  | { type: 'WASM_UNAVAILABLE'; error: string; wasmUrl: string }
  | {
      type: 'ACTION_CHOSEN';
      requestId: string;
      action: Action;
      searchStats: AiSearchStats;
    }
  | { type: 'ERROR'; requestId?: string; message: string };

export type EngineStatus = 'Idle' | 'Active' | 'ProbeActive' | 'Terminal';

export interface HumanTableSnapshot {
  humanSeat: PlayerId;
  myHand: CardMask;
  public: PublicObservation;
  legalActions: Action[];
  hudContract: CombatHudContract;
  engineStatus: EngineStatus;
  roundScores: [number, number, number, number] | null;
  fullDealHands: [CardMask, CardMask, CardMask, CardMask] | null;
}

export interface ReviewTurn {
  turnIndex:number; view:AiView; playerMove:Action; bestMove:Action; evLoss:number;
  severity:'Good'|'Inaccuracy'|'Mistake'|'Blunder';
  reasons:{code:string;before:number;after:number;threatSeat:number;threatCards:number;bombProb:number}[];
  winProbBefore:number; winProbAfter:number; deep:boolean;
}
export type TableWorkerRequest =
  | { type: 'REPLAY'; roundToken:number; turnIndex:number; seed:number }
  | { type: 'INIT_WASM'; wasmUrl: string; port: MessagePort }
  | {
      type: 'START_ROUND'; behavior?:import('../utils/behavior.ts').PlayerBehaviorProfile; arena?:boolean; tacticalErrors?:number[];
      roundToken: number;
      seed: number;
      ruleConfig: RuleConfig;
      memoryLevel: MemoryLevel;
      assistanceMode: AssistanceMode;
      tacticalBalance?: boolean[];
      exactRecall?: boolean;
      cadence: ProbeCadence;
      timerPolicy: TimerPolicy;
      drillArchetype?: DrillArchetype;
      userProfile?: UserMemoryProfile;
      humanSeat?: PlayerId;
      isFirstGame?: boolean;
    }
  | { type: 'SUBMIT_HUMAN_ACTION'; action: Action; nowMs: number }
  | { type: 'REQUEST_AI_VIEW'; requestId: string; seat: PlayerId; budgetMs: number; masked: boolean }
  | {
      type: 'APPLY_BOT_ACTION';
      seat: PlayerId;
      action: Action;
      nowMs: number;
      searchStats?: AiSearchStats;
    }
  | {
      type: 'SUBMIT_PROBE_ANSWER';
      probeId: number;
      answer: ProbeAnswer | null;
      latencyMs: number;
      timedOut: boolean;
    }
  | { type: 'GET_FORENSIC_REPORT' };

export type TableWorkerResponse = { roundToken?: number } & (
  | { type:'REVIEW'; turns:ReviewTurn[]; elapsed:number; error?:string }
  | { type: 'READY'; version: string }
  | { type: 'WASM_UNAVAILABLE'; error: string; wasmUrl: string }
  | { type: 'TABLE_SNAPSHOT'; snapshot: HumanTableSnapshot }
  | { type: 'PROBE_TRIGGERED'; probe: ProbeInstance }
  | {
      type: 'PROBE_RECORDED';
      probeId: number;
      latencyMs: number;
      immediateFeedback?: {
        isCorrect: boolean;
        expected: ProbeAnswer;
        primaryError: MemoryErrorKind | null;
      };
    }
  | {
      type: 'ROUND_TERMINAL';
      roundScores: [number, number, number, number];
      forensicReport: MatchForensicReport;
      fullDealHands: [CardMask, CardMask, CardMask, CardMask];
    }
  | { type: 'ERROR'; message: string });
