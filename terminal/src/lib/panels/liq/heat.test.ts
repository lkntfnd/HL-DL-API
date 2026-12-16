import { describe, expect, it } from 'vitest';
import { heatFraction, heatRange, heatStep, maxOf } from './heat';

describe('heat range', () => {
  it('starts at the MIN filter and spans 100x when the visible rows are smaller', () => {
    expect(heatRange(10_000, 1_000, 250_000)).toEqual({ floor: 10_000, ceil: 1_000_000 });
  });

  it('stretches the ceiling to the biggest visible row', () => {
    expect(heatRange(10_000, 1_000, 40_000_000)).toEqual({ floor: 10_000, ceil: 40_000_000 });
  });

  it('falls back to the default floor when MIN is ALL', () => {
    expect(heatRange(0, 1_000, 0)).toEqual({ floor: 1_000, ceil: 100_000 });
  });

  it('takes the largest value of the rows', () => {
    expect(maxOf([{ n: 3 }, { n: 9 }, { n: 4 }], (r) => r.n)).toBe(9);
    expect(maxOf([], () => 1)).toBe(0);
  });
});

describe('heat scale over a $10K floor and $1M ceiling', () => {
  const range = { floor: 10_000, ceil: 1_000_000 };
  it.each([
    [5_000, 0, 1],
    [10_000, 0, 1],
    [21_544, 1 / 6, 1],
    [31_623, 0.25, 2],
    [100_000, 0.5, 3],
    [316_228, 0.75, 5],
    [1_000_000, 1, 6],
    [250_000_000, 1, 6],
  ])('%s USD -> fraction %s, step %s', (usd, fraction, step) => {
    expect(heatFraction(usd, range)).toBeCloseTo(fraction, 3);
    expect(heatStep(usd, range)).toBe(step);
  });
});
