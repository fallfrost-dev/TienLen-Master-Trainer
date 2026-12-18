import {
  CardMask,
  MatchForensicReport,
  ProbeInstance,
  PublicEvent,
  UserMemoryProfile,
} from '../types/protocol.ts';
import { makeCardId, maskFromCards } from './cards.ts';

/**
 * Sample-only inspection data so UI views (52-card matrix, decay chart, adaptive drill profile)
 * can be visually verified while the Rust WASM binary (tienlen_wasm.wasm) is pending build in M5b.
 * NEVER represents real Master AI execution.
 */
export const INITIAL_USER_MEMORY_PROFILE: UserMemoryProfile = {
  totalMatches: 14,
  totalProbes: 42,
  errorEma: [0.28, 0.19, 0.24, 0.11, 0.16, 0.34],
  rankTierErrorEma: [0.14, 0.21, 0.26, 0.28],
  suitErrorEma: [0.23, 0.15, 0.08],
  relativeSeatErrorEma: [0, 0.18, 0.29, 0.14],
  phaseErrorEma: [0.12, 0.22, 0.31],
  levelMastery: [
    { combatRounds: 6, combatProbes: 18, rollingWeightedScore: 88.4, latePhaseScore: 84.0 },
    { combatRounds: 5, combatProbes: 15, rollingWeightedScore: 80.5, latePhaseScore: 76.2 },
    { combatRounds: 3, combatProbes: 9, rollingWeightedScore: 74.1, latePhaseScore: 67.5 },
    { combatRounds: 0, combatProbes: 0, rollingWeightedScore: 0, latePhaseScore: 0 },
    { combatRounds: 0, combatProbes: 0, rollingWeightedScore: 0, latePhaseScore: 0 },
  ],
};

export const SAMPLE_HUMAN_HAND_CARDS = [
  makeCardId(0, 0), // 3♠
  makeCardId(0, 2), // 3♦
  makeCardId(2, 1), // 5♣
  makeCardId(3, 0), // 6♠
  makeCardId(4, 2), // 7♦
  makeCardId(5, 3), // 8♥
  makeCardId(6, 1), // 9♣
  makeCardId(7, 2), // 10♦
  makeCardId(8, 3), // J♥
  makeCardId(9, 0), // Q♠
  makeCardId(10, 1), // K♣
  makeCardId(11, 2), // A♦
  makeCardId(12, 0), // 2♠
];

const SAMPLE_EVENTS: PublicEvent[] = [
  {
    type: 'ComboPlayed',
    player: 0,
    combo: {
      kind: { type: 'Single' },
      mask: maskFromCards([makeCardId(0, 0)]),
      highCard: makeCardId(0, 0),
    },
    isCut: false,
  },
  {
    type: 'ComboPlayed',
    player: 1,
    combo: {
      kind: { type: 'Single' },
      mask: maskFromCards([makeCardId(9, 3)]), // Q♥
      highCard: makeCardId(9, 3),
    },
    isCut: false,
  },
  {
    type: 'Passed',
    player: 2,
  },
  {
    type: 'ComboPlayed',
    player: 3,
    combo: {
      kind: { type: 'Single' },
      mask: maskFromCards([makeCardId(12, 2)]), // 2♦
      highCard: makeCardId(12, 2),
    },
    isCut: false,
  },
  {
    type: 'TrickWon',
    trickWinner: 3,
    nextLeader: 3,
  },
  {
    type: 'ComboPlayed',
    player: 3,
    combo: {
      kind: { type: 'Pair' },
      mask: maskFromCards([makeCardId(10, 2), makeCardId(10, 3)]), // K♦ K♥
      highCard: makeCardId(10, 3),
    },
    isCut: false,
  },
];

const SAMPLE_DEAL: [CardMask, CardMask, CardMask, CardMask] = [
  maskFromCards(SAMPLE_HUMAN_HAND_CARDS),
  maskFromCards([
    makeCardId(1, 0),
    makeCardId(1, 1),
    makeCardId(2, 0),
    makeCardId(4, 0),
    makeCardId(5, 1),
    makeCardId(6, 2),
    makeCardId(7, 0),
    makeCardId(8, 1),
    makeCardId(9, 3),
    makeCardId(10, 0),
    makeCardId(11, 0),
    makeCardId(11, 1),
    makeCardId(12, 1),
  ]),
  maskFromCards([
    makeCardId(0, 1),
    makeCardId(1, 2),
    makeCardId(2, 2),
    makeCardId(3, 1),
    makeCardId(3, 2),
    makeCardId(4, 1),
    makeCardId(5, 0),
    makeCardId(6, 0),
    makeCardId(7, 1),
    makeCardId(8, 0),
    makeCardId(9, 1),
    makeCardId(11, 3),
    makeCardId(12, 3),
  ]),
  maskFromCards([
    makeCardId(0, 3),
    makeCardId(1, 3),
    makeCardId(2, 3),
    makeCardId(3, 3),
    makeCardId(4, 3),
    makeCardId(5, 2),
    makeCardId(6, 3),
    makeCardId(7, 3),
    makeCardId(8, 2),
    makeCardId(9, 2),
    makeCardId(10, 2),
    makeCardId(10, 3),
    makeCardId(12, 2),
  ]),
];

export const SAMPLE_FORENSIC_REPORT: MatchForensicReport = {
  matchSeed: 0x51a7_9021,
  level: 3,
  assistanceMode: 'CombatStandard',
  rawAccuracyPct: 75.0,
  latencyWeightedScore: 71.4,
  medianLatencyMs: 2840,
  grade: 'B',
  errorCounts: [1, 1, 0, 0, 1, 1],
  suitConfusionBreakdown: [1, 0, 0],
  seatConfusionMatrix: [
    [0, 0, 0, 0],
    [0, 2, 0, 0],
    [0, 0, 1, 0],
    [0, 0, 0, 1],
  ],
  phaseScores: [
    { probeCount: 2, rawAccuracyPct: 100, weightedScore: 92.5, medianLatencyMs: 1820 },
    { probeCount: 1, rawAccuracyPct: 66.7, weightedScore: 61.2, medianLatencyMs: 3150 },
    { probeCount: 1, rawAccuracyPct: 50.0, weightedScore: 44.0, medianLatencyMs: 4210 },
  ],
  retentionDecayIndex: -48.5,
  lagAccuracy: [100.0, 75.0, 50.0],
  fullDealHands: SAMPLE_DEAL,
  eventHistory: SAMPLE_EVENTS,
  tacticalBlindnessNotes: [
    {
      eventSeq: 2,
      trickIndex: 0,
      relatedError: 'PassInferenceBlindness',
      summary: 'Predator (Seat 2) đã Pass trước Q♥ — trần bài đang bị chặn từ Q trở xuống.',
    },
    {
      eventSeq: 3,
      trickIndex: 0,
      relatedError: 'MissedPig',
      summary: '2♦ đã ra ở lượt 4; giữ 2♠ cuối bài không đủ chặn 2♥ chưa xuất hiện.',
    },
  ],
  probeAudits: [
    {
      probe: {
        probeId: 101,
        kind: 'MissingSuitRecall',
        firedAtEventSeq: 4,
        lastRelevantEventSeq: 3,
        playedCardsAtFire: 3,
        window: 'TrickBoundary',
        payload: { type: 'MissingSuit', rank: 12, polarity: 'Unseen' },
        expected: { type: 'SuitMask', suitMask: 0b1010 }, // 2♣, 2♥ unseen (2♠ in hand, 2♦ played)
        timeoutMs: 7000,
      },
      userAnswer: { type: 'SuitMask', suitMask: 0b1010 },
      timedOut: false,
      responseLatencyMs: 1820,
      accuracyRatio: 1.0,
      weightedScore: 1.0,
      phaseBucket: 'Early',
      lagBucket: 'Short',
      primaryError: null,
      secondaryErrors: [],
      suitDetail: null,
      phantomDetail: null,
    },
    {
      probe: {
        probeId: 102,
        kind: 'PassSignalInference',
        firedAtEventSeq: 5,
        lastRelevantEventSeq: 2,
        playedCardsAtFire: 5,
        window: 'PassWave',
        payload: {
          type: 'PassOnCombo',
          trickIndex: 0,
          facingCombo: {
            kind: { type: 'Single' },
            mask: maskFromCards([makeCardId(9, 3)]),
            highCard: makeCardId(9, 3),
          },
        },
        expected: { type: 'SeatMask', seatMask: 1 << 2 },
        timeoutMs: 7000,
      },
      userAnswer: { type: 'SeatMask', seatMask: 1 << 1 },
      timedOut: false,
      responseLatencyMs: 3150,
      accuracyRatio: 0,
      weightedScore: 0,
      phaseBucket: 'Mid',
      lagBucket: 'Medium',
      primaryError: 'PassInferenceBlindness',
      secondaryErrors: [],
      suitDetail: null,
      phantomDetail: null,
    },
  ],
};

export const SAMPLE_PROBE_PREVIEW: ProbeInstance = {
  probeId: 9001,
  kind: 'MissingSuitRecall',
  firedAtEventSeq: 4,
  lastRelevantEventSeq: 3,
  playedCardsAtFire: 3,
  window: 'TrickBoundary',
  payload: { type: 'MissingSuit', rank: 12, polarity: 'Unseen' },
  timeoutMs: 7000,
};
