import {recordTactical, validProgress} from './tactical.ts';
import {
  MatchForensicReport,
  MEMORY_ERROR_ORDER,
  MemoryErrorKind,
  UserMemoryProfile,
} from '../types/protocol.ts';
import { INITIAL_USER_MEMORY_PROFILE } from './sampleData.ts';

const PROFILE_STORAGE_KEY = 'tienlen_master_user_memory_profile_v1';
const EMA_ALPHA = 0.25;

export function readLocalProfile(): UserMemoryProfile | null {
  try {
    if (typeof localStorage === 'undefined') {
      return null;
    }
    const raw = localStorage.getItem(PROFILE_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as UserMemoryProfile;
    if (
      !validProgress(parsed.tactical) ||
      !Array.isArray(parsed.errorEma) ||
      parsed.errorEma.length !== 6 ||
      !Array.isArray(parsed.levelMastery) ||
      parsed.levelMastery.length !== 5
    ) {
      return null;
    }
    return parsed;
  } catch {
    return null;
  }
}

export function loadUserMemoryProfile(): UserMemoryProfile {
  return readLocalProfile() ?? cloneInitialProfile();
}

export function saveUserMemoryProfile(profile: UserMemoryProfile): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(PROFILE_STORAGE_KEY, JSON.stringify(profile));
    }
  } catch {
    // Ignore storage quota errors cleanly
  }
}

function cloneInitialProfile(): UserMemoryProfile {
  return {
    ...INITIAL_USER_MEMORY_PROFILE,
    errorEma: [...INITIAL_USER_MEMORY_PROFILE.errorEma],
    rankTierErrorEma: [...INITIAL_USER_MEMORY_PROFILE.rankTierErrorEma],
    suitErrorEma: [...INITIAL_USER_MEMORY_PROFILE.suitErrorEma],
    relativeSeatErrorEma: [...INITIAL_USER_MEMORY_PROFILE.relativeSeatErrorEma],
    phaseErrorEma: [...INITIAL_USER_MEMORY_PROFILE.phaseErrorEma],
    levelMastery: INITIAL_USER_MEMORY_PROFILE.levelMastery.map((m) => ({ ...m })) as UserMemoryProfile['levelMastery'],
  };
}

function testedErrorsForProbeKind(kind: string): MemoryErrorKind[] {
  switch (kind) {
    case 'MissingSuitRecall':
      return ['MissedPig', 'SuitConfusion', 'PhantomCardRecall'];
    case 'UnseenCountRecall':
      return ['MissedPig', 'PhantomCardRecall'];
    case 'BombAndCutHistory':
      return ['OwnerAttributionError', 'PhantomCardRecall'];
    case 'OwnerAttribution':
      return ['MissedPig', 'OwnerAttributionError'];
    case 'DeadCardInference':
      return ['MissedPig', 'PhantomCardRecall'];
    case 'PassSignalInference':
      return ['PassInferenceBlindness'];
    case 'CardPresenceSet':
      return ['MissedPig', 'SuitConfusion', 'PhantomCardRecall'];
    case 'FinishRecall':
      return ['OrderSequenceError', 'PhantomCardRecall'];
    case 'RelativeOrderPair':
    case 'TrickSequenceReconstruction':
      return ['OrderSequenceError', 'OwnerAttributionError', 'PhantomCardRecall'];
    default:
      return ['PhantomCardRecall'];
  }
}

/**
 * Mirrors `UserMemoryProfile::update_from_report` from `crates/tienlen-memory/src/drills.rs`.
 */
export function updateProfileFromReport(
  prev: UserMemoryProfile,
  report: MatchForensicReport,
): UserMemoryProfile {
  const next: UserMemoryProfile = {
    tactical: recordTactical(prev.tactical, report.probeAudits),
    totalMatches: prev.totalMatches + 1,
    totalProbes: prev.totalProbes + report.probeAudits.length,
    errorEma: [...prev.errorEma],
    rankTierErrorEma: [...prev.rankTierErrorEma],
    suitErrorEma: [...prev.suitErrorEma],
    relativeSeatErrorEma: [...prev.relativeSeatErrorEma],
    phaseErrorEma: [...prev.phaseErrorEma],
    levelMastery: prev.levelMastery.map((m) => ({ ...m })) as UserMemoryProfile['levelMastery'],
  };

  for (const audit of report.probeAudits) {
    const tested = audit.probe.payload.type === 'Tactical'
      ? [] : testedErrorsForProbeKind(audit.probe.kind);
    for (const kind of tested) {
      const idx = MEMORY_ERROR_ORDER.indexOf(kind);
      if (idx === -1) continue;
      let target = 0;
      if (audit.primaryError === kind) {
        target = 1.0;
      } else if (audit.secondaryErrors.includes(kind)) {
        target = 0.5;
      }
      const old = next.errorEma[idx] ?? 0;
      next.errorEma[idx] = Math.max(0, Math.min(1, (1 - EMA_ALPHA) * old + EMA_ALPHA * target));
    }

    if (audit.suitDetail) {
      const sIdx =
        audit.suitDetail === 'SameColorRed'
          ? 0
          : audit.suitDetail === 'SameColorBlack'
            ? 1
            : 2;
      next.suitErrorEma[sIdx] = (1 - EMA_ALPHA) * (next.suitErrorEma[sIdx] ?? 0) + EMA_ALPHA;
    }

    const pIdx =
      audit.phaseBucket === 'Early' ? 0 : audit.phaseBucket === 'Mid' ? 1 : 2;
    const pTarget = audit.accuracyRatio < 1.0 ? 1.0 : 0.0;
    next.phaseErrorEma[pIdx] =
      (1 - EMA_ALPHA) * (next.phaseErrorEma[pIdx] ?? 0) + EMA_ALPHA * pTarget;
  }

  if (report.probeAudits.length && report.assistanceMode !== 'DrillFocused') {
    const lvlIdx = Math.max(0, Math.min(4, report.level - 1));
    const lm = next.levelMastery[lvlIdx]!;
    lm.combatRounds += 1;
    lm.combatProbes += report.probeAudits.length;
    if (report.probeAudits.length > 0) {
      lm.rollingWeightedScore =
        lm.combatRounds === 1
          ? report.latencyWeightedScore
          : (1 - EMA_ALPHA) * lm.rollingWeightedScore +
            EMA_ALPHA * report.latencyWeightedScore;
    }
    const lateStats = report.phaseScores[2];
    if (lateStats) {
      lm.latePhaseScore =
        lm.combatRounds === 1
          ? lateStats.weightedScore
          : (1 - EMA_ALPHA) * lm.latePhaseScore + EMA_ALPHA * (lateStats.weightedScore);
    }
  }

  return next;
}
