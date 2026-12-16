export const DIVERGING_STEPS = 4;

export function divergingStep(value: number | null, thresholds: readonly number[]): number {
  if (value === null || !Number.isFinite(value)) return 0;
  const abs = Math.abs(value);
  let step = 0;
  for (const t of thresholds) if (abs >= t) step += 1;
  return value < 0 && step > 0 ? -step : step;
}

export function sequentialStep(value: number | null, thresholds: readonly number[]): number {
  if (value === null || !Number.isFinite(value) || value <= 0) return 0;
  let step = 0;
  for (const t of thresholds) if (value >= t) step += 1;
  return step;
}

export function share(part: number, whole: number): number | null {
  return whole > 0 && Number.isFinite(part) ? Math.min(1, Math.max(0, part / whole)) : null;
}

export function barFraction(value: number | null, max: number): number {
  if (value === null || !Number.isFinite(value) || !(max > 0)) return 0;
  return Math.min(1, Math.abs(value) / max);
}
