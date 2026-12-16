export const HEAT_FLOOR_USD = 1_000;
export const HEAT_CEIL_USD = 10_000_000;
export const HEAT_STEPS = 6;

export function heatFraction(notional: number): number {
  if (!(notional > HEAT_FLOOR_USD)) return 0;
  const span = Math.log10(HEAT_CEIL_USD) - Math.log10(HEAT_FLOOR_USD);
  return Math.min(1, (Math.log10(notional) - Math.log10(HEAT_FLOOR_USD)) / span);
}

export function heatStep(notional: number): number {
  return Math.max(1, Math.ceil(heatFraction(notional) * HEAT_STEPS));
}
