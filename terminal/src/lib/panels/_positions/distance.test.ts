import { describe, expect, it } from 'vitest';
import { distanceToLiqPct, proximity, proximityStep } from './distance';

describe('distance to liquidation', () => {
  it.each([
    [100, 90, 10],
    [100, 125, 25],
    [100_000, 98_000, 2],
    [0.5, 0.4, 20],
  ])('mark %s, liq %s -> %s %%', (mark, liq, pct) => {
    expect(distanceToLiqPct(mark, liq)).toBeCloseTo(pct, 9);
  });

  it('is unknown without a positive mark and liquidation price', () => {
    expect(distanceToLiqPct(undefined, 90)).toBeNull();
    expect(distanceToLiqPct(100, null)).toBeNull();
    expect(distanceToLiqPct(0, 90)).toBeNull();
    expect(distanceToLiqPct(100, 0)).toBeNull();
    expect(distanceToLiqPct(Number.NaN, 90)).toBeNull();
  });

  it.each([
    [0, 1, 6],
    [0.1, 1, 6],
    [0.2, 0.849, 6],
    [0.49, 0.655, 6],
    [0.5, 0.651, 4],
    [2.5, 0.301, 2],
    [10, 0, 1],
    [60, 0, 1],
    [null, 0, 1],
  ])('distance %s %% -> proximity %s, heat step %s', (distance, expected, step) => {
    expect(proximity(distance)).toBeCloseTo(expected, 3);
    expect(proximityStep(distance)).toBe(step);
  });
});
