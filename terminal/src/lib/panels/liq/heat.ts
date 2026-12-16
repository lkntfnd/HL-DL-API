export const HEAT_STEPS = 6;
export const HEAT_SPAN = 100;

export interface HeatRange {
  floor: number;
  ceil: number;
}

// The floor is the panel's MIN filter, so the smallest row it can show starts the ramp; the
// ceiling reaches the biggest visible row when that is above 100x the floor.
export function heatRange(minUsd: number, fallbackFloor: number, visibleMax: number): HeatRange {
  const floor = minUsd > 0 ? minUsd : fallbackFloor;
  const ceil = Math.max(floor * HEAT_SPAN, Number.isFinite(visibleMax) ? visibleMax : 0);
  return { floor, ceil };
}

export function heatFraction(usd: number, range: HeatRange): number {
  if (!(usd > range.floor)) return 0;
  const span = Math.log10(range.ceil) - Math.log10(range.floor);
  return Math.min(1, (Math.log10(usd) - Math.log10(range.floor)) / span);
}

export function heatStep(usd: number, range: HeatRange): number {
  return Math.max(1, Math.ceil(heatFraction(usd, range) * HEAT_STEPS));
}

export function maxOf<T>(rows: readonly T[], value: (row: T) => number): number {
  let max = 0;
  for (const row of rows) {
    const v = value(row);
    if (v > max) max = v;
  }
  return max;
}
