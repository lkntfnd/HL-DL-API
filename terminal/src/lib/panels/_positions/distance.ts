export const PROXIMITY_FULL_PCT = 0.1;
export const PROXIMITY_EMPTY_PCT = 10;
export const PROXIMITY_HOT_PCT = 0.5;

export function distanceToLiqPct(
  mark: number | null | undefined,
  liq: number | null | undefined,
): number | null {
  if (typeof mark !== 'number' || !Number.isFinite(mark) || mark <= 0) return null;
  if (typeof liq !== 'number' || !Number.isFinite(liq) || liq <= 0) return null;
  return (Math.abs(mark - liq) / mark) * 100;
}

// Log scale, so 0.2 % and 2.5 % sit far apart while 10 % and beyond read as safe.
export function proximity(distancePct: number | null): number {
  if (distancePct === null || !(distancePct >= 0)) return 0;
  if (distancePct <= PROXIMITY_FULL_PCT) return 1;
  const span = Math.log10(PROXIMITY_EMPTY_PCT / PROXIMITY_FULL_PCT);
  return Math.max(0, 1 - Math.log10(distancePct / PROXIMITY_FULL_PCT) / span);
}

export function proximityStep(distancePct: number | null): number {
  if (distancePct !== null && distancePct >= 0 && distancePct < PROXIMITY_HOT_PCT) return 6;
  return Math.min(5, Math.max(1, Math.ceil(proximity(distancePct) * 5)));
}
