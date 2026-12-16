import { describe, expect, it } from 'vitest';
import { distanceToLiqPct, proximity } from './distance';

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
    [0, 1],
    [5, 0.8],
    [12.5, 0.5],
    [25, 0],
    [60, 0],
    [null, 0],
  ])('proximity of %s %% is %s', (distance, expected) => {
    expect(proximity(distance)).toBeCloseTo(expected, 9);
  });
});
