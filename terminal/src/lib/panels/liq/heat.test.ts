import { describe, expect, it } from 'vitest';
import { heatFraction, heatStep } from './heat';

describe('notional heat scale', () => {
  it.each([
    [500, 0, 1],
    [1_000, 0, 1],
    [10_000, 0.25, 2],
    [100_000, 0.5, 3],
    [316_228, 0.625, 4],
    [1_000_000, 0.75, 5],
    [10_000_000, 1, 6],
    [250_000_000, 1, 6],
  ])('%s USD -> fraction %s, step %s', (usd, fraction, step) => {
    expect(heatFraction(usd)).toBeCloseTo(fraction, 3);
    expect(heatStep(usd)).toBe(step);
  });
});
