import { describe, expect, it } from 'vitest';
import {
  AiView,
  BLACK_CARDS_MASK,
  computeLatencyWeightedScore,
  createCombatHudContract,
  DEFAULT_PENALTY_TABLE,
  DEFAULT_RULE_CONFIG,
  FULL_DECK_MASK,
  gradeForScore,
  HIGH_TIER_MASK,
  JACK_TO_TWO_MASK,
  LEVEL_FOCUS_SPECS,
  MID_HIGH_MASK,
  ProbeInstance,
  RED_CARDS_MASK,
  sanitizeAiView,
  selectRecommendedDrill,
  TWOS_MASK,
} from '../types/protocol.ts';
import {
  cardRank,
  cardSuit,
  makeCardId,
  maskCount,
  maskDifference,
  maskFromCards,
  maskHasCard,
  maskHighCard,
  maskIntersect,
  maskToCards,
  maskUnion,
} from '../utils/cards.ts';
import { INITIAL_USER_MEMORY_PROFILE } from '../utils/sampleData.ts';

describe('Protocol & Rules Spec Invariants', () => {
  it('encodes card_id = rank * 4 + suit with 3♠=0 and 2♥=51', () => {
    expect(makeCardId(0, 0)).toBe(0); // 3♠
    expect(makeCardId(12, 0)).toBe(48); // 2♠
    expect(makeCardId(12, 3)).toBe(51); // 2♥
    expect(cardRank(51)).toBe(12);
    expect(cardSuit(51)).toBe(3);
  });

  it('maintains lossless 52-bit CardMask inside JS safe integer bounds', () => {
    expect(Number.isSafeInteger(FULL_DECK_MASK)).toBe(true);
    expect(maskCount(FULL_DECK_MASK)).toBe(52);
    expect(maskCount(TWOS_MASK)).toBe(4);
    expect(maskCount(HIGH_TIER_MASK)).toBe(16);
    expect(maskCount(JACK_TO_TWO_MASK)).toBe(20);
    expect(maskCount(MID_HIGH_MASK)).toBe(28);
    expect(maskCount(RED_CARDS_MASK)).toBe(26);
    expect(maskCount(BLACK_CARDS_MASK)).toBe(26);
    expect(maskUnion(RED_CARDS_MASK, BLACK_CARDS_MASK)).toBe(FULL_DECK_MASK);
    expect(maskIntersect(RED_CARDS_MASK, BLACK_CARDS_MASK)).toBe(0);
    expect(maskHasCard(TWOS_MASK, 48)).toBe(true);
    expect(maskHasCard(TWOS_MASK, 51)).toBe(true);
    expect(maskHasCard(TWOS_MASK, 47)).toBe(false);
    expect(maskHighCard(TWOS_MASK)).toBe(51);
  });

  it('roundtrips CardId lists through BigInt-backed mask helpers', () => {
    const ids = [0, 7, 19, 36, 48, 51];
    const mask = maskFromCards(ids);
    expect(maskToCards(mask)).toEqual(ids);
    expect(maskDifference(mask, maskFromCards([7, 51]))).toBe(
      maskFromCards([0, 19, 36, 48]),
    );
  });

  it('matches default RuleConfig and PenaltyTable from RULES_SPEC.md', () => {
    expect(DEFAULT_RULE_CONFIG.gameMode).toBe('DemLa');
    expect(DEFAULT_RULE_CONFIG.mustPlay3SpadesFirstGame).toBe(true);
    expect(DEFAULT_RULE_CONFIG.forbidEndingWith2).toBe(false);
    expect(DEFAULT_RULE_CONFIG.fourPairsNoTurnNeeded).toBe(true);
    expect(DEFAULT_RULE_CONFIG.enableToiTrang).toBe(true);
    expect(DEFAULT_PENALTY_TABLE).toEqual({
      black2: 3,
      red2: 6,
      threePairs: 6,
      quad: 10,
      fourPairs: 12,
      fivePairs: 16,
      sixPairs: 20,
    });
  });

  it('strictly enforces No-Assistance Combat HUD contract in CombatStandard & CombatProBlind', () => {
    for (const mode of ['CombatStandard', 'CombatProBlind'] as const) {
      const hud = createCombatHudContract(mode, {
        immediateCorrectionInDrill: true,
        showCountersInDrill: true,
      });
      expect(hud.showHudCardCounters).toBe(false);
      expect(hud.showPlayedCardLog).toBe(false);
      expect(hud.showLiveMemoryTracker).toBe(false);
      expect(hud.showCountHintBadges).toBe(false);
      expect(hud.showPassOrBombBadges).toBe(false);
      expect(hud.probeFeedback).toBe('DeferredPostMatch');
    }

    expect(createCombatHudContract('CombatStandard').opponentDisplay).toBe(
      'PhysicalStackOnly',
    );
    expect(createCombatHudContract('CombatProBlind').opponentDisplay).toBe(
      'BlankHiddenStack',
    );
  });

  it('strips leaked hidden state fields in sanitizeAiView', () => {
    const polluted = {
      viewer: 1,
      myHand: maskFromCards([0, 4, 8]),
      hands: [1, 2, 3, 4], // forbidden hidden field
      rngSeed: 99999, // forbidden hidden field
      public: {
        config: DEFAULT_RULE_CONFIG,
        isFirstGame: true,
        startingPlayer: 0,
        currentTurn: 1,
        phase: 'Playing',
        handCounts: [13, 13, 13, 13],
        finishedOrder: [],
        playedCardsMask: 0,
        currentTrick: null,
        publicScoresDelta: [0, 0, 0, 0],
        eventHistory: [],
      },
      legalActions: [{ type: 'Pass' }],
    } as unknown as AiView;

    const clean = sanitizeAiView(polluted);
    expect('hands' in clean).toBe(false);
    expect('rngSeed' in clean).toBe(false);
    expect(clean.viewer).toBe(1);
    expect(clean.myHand).toBe(maskFromCards([0, 4, 8]));
  });

  it('computes latency-weighted score and forensic grades accurately', () => {
    expect(computeLatencyWeightedScore(1.0, 1200, 5000, false)).toBe(1.0);
    expect(computeLatencyWeightedScore(1.0, 5000, 5000, false)).toBeCloseTo(0.85, 5);
    expect(computeLatencyWeightedScore(1.0, 5000, 5000, true)).toBe(0);
    expect(gradeForScore(98)).toBe('S+');
    expect(gradeForScore(84.9)).toBe('B');
    expect(gradeForScore(95)).toBe('S');
    expect(gradeForScore(85)).toBe('A');
    expect(gradeForScore(74)).toBe('B');
    expect(gradeForScore(60)).toBe('C');
    expect(gradeForScore(40)).toBe('D');
  });

  it('defines progressive cognitive scopes across L1..L5 and recommends top weakness drill', () => {
    expect(LEVEL_FOCUS_SPECS[1].enablesDeadCardInference).toBe(false);
    expect(LEVEL_FOCUS_SPECS[2].ownerAttributionMask).toBe(HIGH_TIER_MASK);
    expect(LEVEL_FOCUS_SPECS[3].enablesPassInference).toBe(true);
    expect(LEVEL_FOCUS_SPECS[4].presenceMask).toBe(FULL_DECK_MASK);
    expect(LEVEL_FOCUS_SPECS[5].enablesSequenceReconstruction).toBe(true);

    const rec = selectRecommendedDrill(INITIAL_USER_MEMORY_PROFILE);
    expect(rec.worstError).toBe('PassInferenceBlindness');
    expect(rec.archetype).toBe('PassTrapDiscipline');
  });

  it('ensures ProbeInstance expected answer is optional/omittable for Combat deferred grading', () => {
    const promptOnly: ProbeInstance = {
      probeId: 1,
      kind: 'OwnerAttribution',
      firedAtEventSeq: 6,
      lastRelevantEventSeq: 4,
      playedCardsAtFire: 6,
      window: 'TrickBoundary',
      payload: { type: 'OwnerAttribution', cardId: 39 },
      timeoutMs: 7000,
    };
    expect(promptOnly.expected).toBeUndefined();
  });
});
