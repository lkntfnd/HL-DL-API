export const PROXIMITY_RANGE_PCT = 25;

export function distanceToLiqPct(
  mark: number | null | undefined,
  liq: number | null | undefined,
): number | null {
  if (typeof mark !== 'number' || !Number.isFinite(mark) || mark <= 0) return null;
  if (typeof liq !== 'number' || !Number.isFinite(liq) || liq <= 0) return null;
  return (Math.abs(mark - liq) / mark) * 100;
}

export function proximity(distancePct: number | null): number {
  if (distancePct === null || !(distancePct >= 0)) return 0;
  return Math.max(0, 1 - distancePct / PROXIMITY_RANGE_PCT);
}
