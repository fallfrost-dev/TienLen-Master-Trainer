import {gradeForScore, LEVEL_FOCUS_SPECS, TacticalProgress, ProbeAuditRecord} from '../types/protocol.ts';

export const TACTICAL_ERRORS = [
  'Quên heo, A, K, Q', 'Đếm sai lá hoặc bộ lớn hơn', 'Bỏ sót giá trị đã hết',
  'Đọc sai tín hiệu bỏ lượt', 'Đánh giá sai nguy cơ có hàng', 'Chọn sai nhịp đánh',
];
const LEVEL = [1, 2, 2, 3, 3, 4, 4, 5, 5] as const;
const GROUP = [0, 1, 2, 1, 1, 3, 4, 5, 5] as const;

export function validProgress(progress?: TacticalProgress): boolean {
  if (progress === undefined) return true;
  return !!progress && Array.isArray(progress.balance) && progress.balance.length <= 20
    && progress.balance.every(v => typeof v === 'boolean')
    && Array.isArray(progress.recent) && progress.recent.length <= 20
    && progress.recent.every(v => v && Number.isInteger(v.code) && v.code >= 1 && v.code <= 9
      && Number.isFinite(v.score) && v.score >= 0 && v.score <= 1)
    && [progress.errors, progress.attempts].every(arr => Array.isArray(arr) && arr.length === 6
      && arr.every(v => Number.isInteger(v) && v >= 0));
}

// Both windows are independent of the bounded match archive. Exact recall and
// historical question formats never reinterpret or overwrite these samples.
export function recordTactical(previous: TacticalProgress | undefined, audits: ProbeAuditRecord[]) {
  const recent = [...(previous?.recent ?? [])];
  const balance = [...(previous?.balance ?? [])];
  const errors: number[] = [...(previous?.errors ?? Array(6).fill(0))];
  const attempts: number[] = [...(previous?.attempts ?? Array(6).fill(0))];
  for (const audit of audits) {
    const {payload, expected} = audit.probe;
    if (payload.type !== 'Tactical') continue;
    const code = payload.code;
    const group = GROUP[code - 1];
    if (group === undefined) continue;
    recent.push({code, score: audit.weightedScore});
    if (code === 5 && expected?.type === 'Count') balance.push(expected.count === 1);
    attempts[group] = (attempts[group] ?? 0) + 1;
    if (audit.accuracyRatio === 0) errors[group] = (errors[group] ?? 0) + 1;
  }
  return {recent: recent.slice(-20), balance: balance.slice(-20), errors, attempts};
}

export function rollingRating(progress?: TacticalProgress) {
  const recent = progress?.recent ?? [];
  let sum = 0, total = 0;
  for (const {code, score} of recent) {
    const level = LEVEL[code - 1];
    if (!level) continue;
    const weight = LEVEL_FOCUS_SPECS[level].difficultyWeight;
    sum += weight * score;
    total += weight;
  }
  const score = total ? Math.round(1000 * sum / total) / 10 : 0;
  return {score, count: recent.length, grade: recent.length === 20 ? gradeForScore(score) : null};
}
