import {
  AiBudgetPreset,
  AssistanceMode,
  DEFAULT_PENALTY_TABLE,
  DEFAULT_RULE_CONFIG,
  MatchForensicReport,
  MemoryLevel,
  ProbeCadence,
  RuleConfig,
  TimerPolicy,
  UserMemoryProfile,
} from '../types/protocol.ts';
import {validProgress} from './tactical.ts';
import { saveUserMemoryProfile } from './profile.ts';

export type MobileHandLayout = 'fan' | 'rows';

export interface Effects {
  motion: boolean;
  sound: boolean;
  volume: number;
  haptics: boolean;
}

export const DEFAULT_EFFECTS: Effects = { motion: true, sound: true, volume: 35, haptics: true };

export interface AppPreferences {
  effects: Effects;
  memoryLevel: MemoryLevel;
  assistanceMode: AssistanceMode;
  exactRecall?: boolean;
  cadence: ProbeCadence;
  timerPolicy: TimerPolicy;
  strictBlindProbeHand: boolean;
  ruleConfig: RuleConfig;
  aiBudget: AiBudgetPreset;
  mobileHandLayout: MobileHandLayout;
  batterySaver: boolean;
  playbackMs: number;
  pacingVersion: 2;
  smartSelect: boolean;
}

export interface StoredMatchRecord {
  id: string;
  playedAtIso: string;
  roundScores: [number, number, number, number];
  report: MatchForensicReport;
}

export interface TrainerBackupV1 {
  schemaVersion: 1;
  app: 'tienlen-master-trainer';
  exportedAtIso: string;
  profile: UserMemoryProfile;
  preferences: AppPreferences;
  matchHistory: StoredMatchRecord[];
}

const PREFS_STORAGE_KEY = 'tienlen_master_preferences_v1';
const HISTORY_FALLBACK_KEY = 'tienlen_master_match_history_v1';
const IDB_NAME = 'tienlen_master_trainer_db';
const IDB_VERSION = 1;
const IDB_STORE_KV = 'kv';
const IDB_HISTORY_KEY = 'match_history';
const IDB_BACKUP_SNAPSHOT_KEY = 'latest_state';
const MAX_STORED_MATCHES = 30;

export function getDefaultPreferences(): AppPreferences {
  return {
    memoryLevel: 2,
    assistanceMode: 'CombatStandard',
    exactRecall: false,
    cadence: 'Standard',
    timerPolicy: { type: 'StrictTimed', autoSubmitOnExpire: true },
    strictBlindProbeHand: false,
    ruleConfig: {
      ...DEFAULT_RULE_CONFIG,
      gameMode: 'NhatNhiBaBet',
      penalties: { ...DEFAULT_PENALTY_TABLE },
    },
    effects: { ...DEFAULT_EFFECTS },
    aiBudget: 'Master450',
    mobileHandLayout: 'fan',
    batterySaver: false,
    playbackMs: 2000,
    pacingVersion: 2,
    smartSelect: true,
  };
}

function isFiniteUnitArray(val: unknown, len: number): val is number[] {
  return (
    Array.isArray(val) &&
    val.length === len &&
    val.every((v) => typeof v === 'number' && Number.isFinite(v) && v >= 0 && v <= 1)
  );
}

export function isValidUserMemoryProfile(val: unknown): val is UserMemoryProfile {
  if (!val || typeof val !== 'object') return false;
  const p = val as Record<string, unknown>;
  if (
    !validProgress((val as UserMemoryProfile).tactical) ||
    typeof p.totalMatches !== 'number' ||
    !Number.isFinite(p.totalMatches) ||
    p.totalMatches < 0 ||
    typeof p.totalProbes !== 'number' ||
    !Number.isFinite(p.totalProbes) ||
    p.totalProbes < 0 ||
    !isFiniteUnitArray(p.errorEma, 6) ||
    !isFiniteUnitArray(p.rankTierErrorEma, 4) ||
    !isFiniteUnitArray(p.suitErrorEma, 3) ||
    !isFiniteUnitArray(p.relativeSeatErrorEma, 4) ||
    !isFiniteUnitArray(p.phaseErrorEma, 3) ||
    !Array.isArray(p.levelMastery) ||
    p.levelMastery.length !== 5
  ) {
    return false;
  }
  return p.levelMastery.every((lm) => {
    if (!lm || typeof lm !== 'object') return false;
    const item = lm as Record<string, unknown>;
    return (
      typeof item.combatRounds === 'number' &&
      Number.isFinite(item.combatRounds) &&
      item.combatRounds >= 0 &&
      typeof item.combatProbes === 'number' &&
      Number.isFinite(item.combatProbes) &&
      item.combatProbes >= 0 &&
      typeof item.rollingWeightedScore === 'number' &&
      Number.isFinite(item.rollingWeightedScore) &&
      item.rollingWeightedScore >= 0 &&
      typeof item.latePhaseScore === 'number' &&
      Number.isFinite(item.latePhaseScore) &&
      item.latePhaseScore >= 0
    );
  });
}

function isValidPenaltyValue(v: unknown): v is number {
  return typeof v === 'number' && Number.isFinite(v) && v >= 0 && v <= 1000;
}

function isValidMatchReport(val: unknown): val is MatchForensicReport {
  if (!val || typeof val !== 'object') return false;
  const r = val as Record<string, unknown>;
  return (
    typeof r.level === 'number' &&
    Number.isFinite(r.level) &&
    typeof r.grade === 'string' &&
    typeof r.latencyWeightedScore === 'number' &&
    Number.isFinite(r.latencyWeightedScore) &&
    typeof r.rawAccuracyPct === 'number' &&
    Number.isFinite(r.rawAccuracyPct) &&
    typeof r.medianLatencyMs === 'number' &&
    Number.isFinite(r.medianLatencyMs) &&
    Array.isArray(r.errorCounts) &&
    r.errorCounts.length === 6 &&
    Array.isArray(r.suitConfusionBreakdown) &&
    r.suitConfusionBreakdown.length === 3 &&
    Array.isArray(r.phaseScores) &&
    r.phaseScores.length === 3 &&
    Array.isArray(r.lagAccuracy) &&
    r.lagAccuracy.length === 3 &&
    Array.isArray(r.tacticalBlindnessNotes) &&
    Array.isArray(r.probeAudits)
  );
}

export function sanitizePreferences(raw: unknown): AppPreferences {
  const def = getDefaultPreferences();
  if (!raw || typeof raw !== 'object') return def;
  const r = raw as Record<string, unknown>;

  const lvl =
    r.memoryLevel === 1 ||
    r.memoryLevel === 2 ||
    r.memoryLevel === 3 ||
    r.memoryLevel === 4 ||
    r.memoryLevel === 5
      ? r.memoryLevel
      : def.memoryLevel;

  const assistanceMode: AssistanceMode =
    r.assistanceMode === 'CombatStandard' ||
    r.assistanceMode === 'CombatProBlind' ||
    r.assistanceMode === 'DrillFocused'
      ? r.assistanceMode
      : def.assistanceMode;

  const cadence: ProbeCadence =
    r.cadence === 'Light' || r.cadence === 'Standard' || r.cadence === 'Intensive'
      ? r.cadence
      : def.cadence;

  let timerPolicy: TimerPolicy = def.timerPolicy;
  if (r.timerPolicy && typeof r.timerPolicy === 'object') {
    const tp = r.timerPolicy as Record<string, unknown>;
    if (tp.type === 'UntimedPractice') {
      timerPolicy = { type: 'UntimedPractice' };
    } else if (tp.type === 'StrictTimed') {
      timerPolicy = {
        type: 'StrictTimed',
        autoSubmitOnExpire:
          typeof tp.autoSubmitOnExpire === 'boolean' ? tp.autoSubmitOnExpire : true,
      };
    }
  }

  const fx = (r.effects ?? {}) as Partial<Effects>;
  const effects: Effects = {
    sound: typeof fx.sound === 'boolean' ? fx.sound : DEFAULT_EFFECTS.sound,
    motion: typeof fx.motion === 'boolean' ? fx.motion : DEFAULT_EFFECTS.motion,
    haptics: typeof fx.haptics === 'boolean' ? fx.haptics : DEFAULT_EFFECTS.haptics,
    volume: typeof fx.volume === 'number' && Number.isFinite(fx.volume)
      ? Math.max(0, Math.min(100, Math.round(fx.volume))) : DEFAULT_EFFECTS.volume,
  };
  const aiBudget: AiBudgetPreset =
    r.aiBudget === 'Fast150' ||
    r.aiBudget === 'Master450' ||
    r.aiBudget === 'Deep1000'
      ? r.aiBudget
      : def.aiBudget;

  const mobileHandLayout: MobileHandLayout =
    r.mobileHandLayout === 'rows' || r.mobileHandLayout === 'fan'
      ? r.mobileHandLayout
      : def.mobileHandLayout;

  const ruleRaw =
    r.ruleConfig && typeof r.ruleConfig === 'object'
      ? (r.ruleConfig as Record<string, unknown>)
      : {};
  const penRaw =
    ruleRaw.penalties && typeof ruleRaw.penalties === 'object'
      ? (ruleRaw.penalties as Record<string, unknown>)
      : {};

  const ruleConfig: RuleConfig = {
    gameMode:
      ruleRaw.gameMode === 'NhatNhiBaBet' || ruleRaw.gameMode === 'DemLa'
        ? ruleRaw.gameMode
        : def.ruleConfig.gameMode,
    mustPlay3SpadesFirstGame:
      typeof ruleRaw.mustPlay3SpadesFirstGame === 'boolean'
        ? ruleRaw.mustPlay3SpadesFirstGame
        : def.ruleConfig.mustPlay3SpadesFirstGame,
    forbidEndingWith2:
      typeof ruleRaw.forbidEndingWith2 === 'boolean'
        ? ruleRaw.forbidEndingWith2
        : def.ruleConfig.forbidEndingWith2,
    fourPairsNoTurnNeeded:
      typeof ruleRaw.fourPairsNoTurnNeeded === 'boolean'
        ? ruleRaw.fourPairsNoTurnNeeded
        : def.ruleConfig.fourPairsNoTurnNeeded,
    enableToiTrang:
      typeof ruleRaw.enableToiTrang === 'boolean'
        ? ruleRaw.enableToiTrang
        : def.ruleConfig.enableToiTrang,
    toiTrangQuad3FirstGame:
      typeof ruleRaw.toiTrangQuad3FirstGame === 'boolean'
        ? ruleRaw.toiTrangQuad3FirstGame
        : def.ruleConfig.toiTrangQuad3FirstGame,
    toiTrangSameColor:
      typeof ruleRaw.toiTrangSameColor === 'boolean'
        ? ruleRaw.toiTrangSameColor
        : def.ruleConfig.toiTrangSameColor,
    penalties: {
      black2: isValidPenaltyValue(penRaw.black2)
        ? penRaw.black2
        : DEFAULT_PENALTY_TABLE.black2,
      red2: isValidPenaltyValue(penRaw.red2)
        ? penRaw.red2
        : DEFAULT_PENALTY_TABLE.red2,
      threePairs: isValidPenaltyValue(penRaw.threePairs)
        ? penRaw.threePairs
        : DEFAULT_PENALTY_TABLE.threePairs,
      quad: isValidPenaltyValue(penRaw.quad)
        ? penRaw.quad
        : DEFAULT_PENALTY_TABLE.quad,
      fourPairs: isValidPenaltyValue(penRaw.fourPairs)
        ? penRaw.fourPairs
        : DEFAULT_PENALTY_TABLE.fourPairs,
      fivePairs: isValidPenaltyValue(penRaw.fivePairs)
        ? penRaw.fivePairs
        : DEFAULT_PENALTY_TABLE.fivePairs,
      sixPairs: isValidPenaltyValue(penRaw.sixPairs)
        ? penRaw.sixPairs
        : DEFAULT_PENALTY_TABLE.sixPairs,
    },
  };

  return {
    exactRecall: r.exactRecall === true,
    memoryLevel: lvl,
    assistanceMode,
    cadence,
    timerPolicy,
    strictBlindProbeHand:
      typeof r.strictBlindProbeHand === 'boolean'
        ? r.strictBlindProbeHand
        : def.strictBlindProbeHand,
    ruleConfig,
    aiBudget,
    mobileHandLayout,
    effects,
    // v1 stored its default on every launch, even when the slider was untouched.
    pacingVersion: 2,
    playbackMs: (r.pacingVersion === 2 || r.playbackMs !== 1200) && typeof r.playbackMs === 'number' && Number.isFinite(r.playbackMs)
      ? Math.max(500, Math.min(5000, Math.round(r.playbackMs / 100) * 100))
      : def.playbackMs,
    smartSelect: typeof r.smartSelect === 'boolean' ? r.smartSelect : def.smartSelect,
    batterySaver:
      typeof r.batterySaver === 'boolean' ? r.batterySaver : def.batterySaver,
  };
}

export function hasLocalStoragePreferences(): boolean {
  try {
    return typeof localStorage !== 'undefined' && localStorage.getItem(PREFS_STORAGE_KEY) !== null;
  } catch {
    return false;
  }
}

export function loadPreferences(): AppPreferences {
  try {
    if (typeof localStorage === 'undefined') return getDefaultPreferences();
    const raw = localStorage.getItem(PREFS_STORAGE_KEY);
    if (!raw) return getDefaultPreferences();
    return sanitizePreferences(JSON.parse(raw));
  } catch {
    return getDefaultPreferences();
  }
}

export function savePreferences(prefs: AppPreferences): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(PREFS_STORAGE_KEY, JSON.stringify(prefs));
    }
  } catch {
    // Ignore storage quota errors
  }
}

function openIdb(): Promise<IDBDatabase | null> {
  if (typeof indexedDB === 'undefined') {
    return Promise.resolve(null);
  }
  return new Promise((resolve) => {
    try {
      const req = indexedDB.open(IDB_NAME, IDB_VERSION);
      req.onupgradeneeded = () => {
        const db = req.result;
        if (!db.objectStoreNames.contains(IDB_STORE_KV)) {
          db.createObjectStore(IDB_STORE_KV);
        }
      };
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => resolve(null);
      req.onblocked = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
}

async function idbGet<T>(key: string): Promise<T | null> {
  const db = await openIdb();
  if (!db) return null;
  return new Promise((resolve) => {
    try {
      const tx = db.transaction(IDB_STORE_KV, 'readonly');
      const store = tx.objectStore(IDB_STORE_KV);
      const req = store.get(key);
      req.onsuccess = () => resolve((req.result as T | undefined) ?? null);
      req.onerror = () => resolve(null);
      tx.oncomplete = () => db.close();
    } catch {
      db.close();
      resolve(null);
    }
  });
}

async function idbSet(key: string, value: unknown): Promise<boolean> {
  const db = await openIdb();
  if (!db) return false;
  return new Promise((resolve) => {
    try {
      const tx = db.transaction(IDB_STORE_KV, 'readwrite');
      const store = tx.objectStore(IDB_STORE_KV);
      store.put(value, key);
      tx.oncomplete = () => {
        db.close();
        resolve(true);
      };
      tx.onerror = () => {
        db.close();
        resolve(false);
      };
      tx.onabort = () => {
        db.close();
        resolve(false);
      };
    } catch {
      db.close();
      resolve(false);
    }
  });
}

function loadHistoryFallback(): StoredMatchRecord[] {
  try {
    if (typeof localStorage === 'undefined') return [];
    const raw = localStorage.getItem(HISTORY_FALLBACK_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? (parsed as StoredMatchRecord[]) : [];
  } catch {
    return [];
  }
}

function saveHistoryFallback(records: StoredMatchRecord[]): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(
        HISTORY_FALLBACK_KEY,
        JSON.stringify(records.slice(0, MAX_STORED_MATCHES)),
      );
    }
  } catch {
    // Ignore storage quota errors
  }
}

export async function loadMatchHistory(): Promise<StoredMatchRecord[]> {
  const fromIdb = await idbGet<StoredMatchRecord[]>(IDB_HISTORY_KEY);
  if (Array.isArray(fromIdb) && fromIdb.length > 0) {
    return fromIdb.slice(0, MAX_STORED_MATCHES);
  }
  return loadHistoryFallback();
}

export async function saveMatchHistory(
  records: StoredMatchRecord[],
): Promise<void> {
  const trimmed = records.slice(0, MAX_STORED_MATCHES);
  saveHistoryFallback(trimmed);
  await idbSet(IDB_HISTORY_KEY, trimmed);
}

export async function appendMatchRecord(
  roundScores: [number, number, number, number],
  report: MatchForensicReport,
): Promise<StoredMatchRecord[]> {
  const existing = await loadMatchHistory();
  const nextRecord: StoredMatchRecord = {
    id: `${Date.now()}-${report.matchSeed}`,
    playedAtIso: new Date().toISOString(),
    roundScores,
    report,
  };
  const nextList = [nextRecord, ...existing].slice(0, MAX_STORED_MATCHES);
  await saveMatchHistory(nextList);
  return nextList;
}

export async function syncStateSnapshotToIdb(
  profile: UserMemoryProfile,
  preferences: AppPreferences,
): Promise<void> {
  await idbSet(IDB_BACKUP_SNAPSHOT_KEY, {
    updatedAtIso: new Date().toISOString(),
    profile,
    preferences,
  });
}

export async function loadStateSnapshotFromIdb(): Promise<{
  profile: UserMemoryProfile;
  preferences: AppPreferences;
} | null> {
  const raw = await idbGet<{
    profile?: unknown;
    preferences?: unknown;
  }>(IDB_BACKUP_SNAPSHOT_KEY);
  if (!raw || typeof raw !== 'object') return null;
  if (!isValidUserMemoryProfile(raw.profile)) return null;
  return {
    profile: raw.profile,
    preferences: sanitizePreferences(raw.preferences),
  };
}

export async function requestPersistentStorage(): Promise<{
  supported: boolean;
  persisted: boolean;
}> {
  if (
    typeof navigator === 'undefined' ||
    !navigator.storage ||
    typeof navigator.storage.persisted !== 'function'
  ) {
    return { supported: false, persisted: false };
  }
  try {
    let persisted = await navigator.storage.persisted();
    if (!persisted && typeof navigator.storage.persist === 'function') {
      persisted = await navigator.storage.persist();
    }
    return { supported: true, persisted };
  } catch {
    return { supported: true, persisted: false };
  }
}

export function createBackupPayload(
  profile: UserMemoryProfile,
  preferences: AppPreferences,
  matchHistory: StoredMatchRecord[],
): TrainerBackupV1 {
  return {
    schemaVersion: 1,
    app: 'tienlen-master-trainer',
    exportedAtIso: new Date().toISOString(),
    profile,
    preferences,
    matchHistory: matchHistory.slice(0, MAX_STORED_MATCHES),
  };
}

export function validateAndParseBackup(
  jsonText: string,
): { ok: true; data: TrainerBackupV1 } | { ok: false; error: string } {
  try {
    const parsed = JSON.parse(jsonText) as Record<string, unknown>;
    if (!parsed || typeof parsed !== 'object') {
      return { ok: false, error: 'Dữ liệu backup không phải JSON object hợp lệ.' };
    }
    if (
      parsed.schemaVersion !== 1 ||
      parsed.app !== 'tienlen-master-trainer'
    ) {
      return {
        ok: false,
        error: 'Sai định dạng backup (cần schemaVersion = 1 của tienlen-master-trainer).',
      };
    }
    if (!isValidUserMemoryProfile(parsed.profile)) {
      return {
        ok: false,
        error: 'Hồ sơ trí nhớ (profile) trong backup bị thiếu hoặc sai cấu trúc.',
      };
    }

    const prefs = sanitizePreferences(parsed.preferences);
    const historyRaw = Array.isArray(parsed.matchHistory)
      ? parsed.matchHistory
      : [];
    const matchHistory: StoredMatchRecord[] = historyRaw
      .filter((item): item is StoredMatchRecord => {
        if (!item || typeof item !== 'object') return false;
        const rec = item as Record<string, unknown>;
        return (
          typeof rec.id === 'string' &&
          typeof rec.playedAtIso === 'string' &&
          Array.isArray(rec.roundScores) &&
          rec.roundScores.length === 4 &&
          rec.roundScores.every((n) => typeof n === 'number' && Number.isFinite(n)) &&
          isValidMatchReport(rec.report)
        );
      })
      .slice(0, MAX_STORED_MATCHES);

    return {
      ok: true,
      data: {
        schemaVersion: 1,
        app: 'tienlen-master-trainer',
        exportedAtIso:
          typeof parsed.exportedAtIso === 'string'
            ? parsed.exportedAtIso
            : new Date().toISOString(),
        profile: parsed.profile,
        preferences: prefs,
        matchHistory,
      },
    };
  } catch (err) {
    return {
      ok: false,
      error:
        err instanceof Error
          ? `Không đọc được JSON: ${err.message}`
          : 'Không đọc được JSON backup.',
    };
  }
}

export async function restoreBackupPayload(
  backup: TrainerBackupV1,
): Promise<void> {
  saveUserMemoryProfile(backup.profile);
  savePreferences(backup.preferences);
  await saveMatchHistory(backup.matchHistory);
  await syncStateSnapshotToIdb(backup.profile, backup.preferences);
}

export async function resetAllLocalProgress(): Promise<{
  profile: UserMemoryProfile;
  preferences: AppPreferences;
  matchHistory: StoredMatchRecord[];
}> {
  try { localStorage.removeItem('tienlen.blunders.v1'); localStorage.removeItem('tienlen.behavior.v1'); } catch { /* unavailable */ }
  const zeroProfile: UserMemoryProfile = {
    totalMatches: 0,
    totalProbes: 0,
    errorEma: [0, 0, 0, 0, 0, 0],
    rankTierErrorEma: [0, 0, 0, 0],
    suitErrorEma: [0, 0, 0],
    relativeSeatErrorEma: [0, 0, 0, 0],
    phaseErrorEma: [0, 0, 0],
    levelMastery: [
      { combatRounds: 0, combatProbes: 0, rollingWeightedScore: 0, latePhaseScore: 0 },
      { combatRounds: 0, combatProbes: 0, rollingWeightedScore: 0, latePhaseScore: 0 },
      { combatRounds: 0, combatProbes: 0, rollingWeightedScore: 0, latePhaseScore: 0 },
      { combatRounds: 0, combatProbes: 0, rollingWeightedScore: 0, latePhaseScore: 0 },
      { combatRounds: 0, combatProbes: 0, rollingWeightedScore: 0, latePhaseScore: 0 },
    ],
  };
  saveUserMemoryProfile(zeroProfile);
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.removeItem(PREFS_STORAGE_KEY);
      localStorage.removeItem(HISTORY_FALLBACK_KEY);
    }
  } catch {
    // Ignore
  }
  await idbSet(IDB_HISTORY_KEY, []);
  const preferences = getDefaultPreferences();
  await syncStateSnapshotToIdb(zeroProfile, preferences);
  return { profile: zeroProfile, preferences, matchHistory: [] };
}
