import { describe, expect, it } from 'vitest';
import { summarize, toSeries } from './chart';
import { rowTarget } from './grid';
import { barFraction, divergingStep, sequentialStep, share } from './scale';
import { ariaSort, nextSort, sortBy } from './sort';

describe('scales', () => {
  const steps = [2, 15, 40, 100];

  it('maps values onto a diverging scale centred on zero', () => {
    expect(
      [-150, -40, -14.9, -2, -1.9, 0, 1, 2, 15, 39, 100, 500].map((v) => divergingStep(v, steps)),
    ).toEqual([-4, -3, -1, -1, 0, 0, 0, 1, 2, 2, 4, 4]);
    expect(divergingStep(null, steps)).toBe(0);
    expect(divergingStep(Number.NaN, steps)).toBe(0);
  });

  it('maps magnitudes onto a sequential scale with zero for nothing', () => {
    const shares = [0.1, 0.25, 0.45, 0.65];
    expect([0, 0.05, 0.1, 0.3, 0.5, 0.65, 1].map((v) => sequentialStep(v, shares))).toEqual([
      0, 0, 1, 2, 3, 4, 4,
    ]);
    expect(sequentialStep(-1, shares)).toBe(0);
    expect(sequentialStep(null, shares)).toBe(0);
  });

  it('computes shares and bar fractions within bounds', () => {
    expect(share(25, 100)).toBe(0.25);
    expect(share(5, 0)).toBeNull();
    expect(share(200, 100)).toBe(1);
    expect(barFraction(-5, 10)).toBe(0.5);
    expect(barFraction(30, 10)).toBe(1);
    expect(barFraction(3, 0)).toBe(0);
    expect(barFraction(null, 10)).toBe(0);
  });
});

describe('sorting', () => {
  const rows = [
    { coin: 'ETH', v: 2 },
    { coin: 'BTC', v: null },
    { coin: 'SOL', v: 5 },
    { coin: 'AVAX', v: 2 },
  ];

  it('sorts numbers either way, ties by coin, unknowns last', () => {
    const coins = (dir: 'asc' | 'desc') =>
      sortBy(
        rows,
        (r) => r.v,
        dir,
        (r) => r.coin,
      ).map((r) => r.coin);
    expect(coins('desc')).toEqual(['SOL', 'AVAX', 'ETH', 'BTC']);
    expect(coins('asc')).toEqual(['AVAX', 'ETH', 'SOL', 'BTC']);
    expect(
      sortBy(
        rows,
        (r) => r.coin,
        'desc',
        (r) => r.coin,
      ).map((r) => r.coin),
    ).toEqual(['SOL', 'ETH', 'BTC', 'AVAX']);
  });

  it('flips the direction on the same key and picks a default on a new key', () => {
    expect(nextSort({ key: 'v', dir: 'desc' }, 'v')).toEqual({ key: 'v', dir: 'asc' });
    expect(nextSort({ key: 'v', dir: 'desc' }, 'coin', ['coin'])).toEqual({
      key: 'coin',
      dir: 'asc',
    });
    expect(nextSort({ key: 'coin', dir: 'asc' }, 'v', ['coin'])).toEqual({ key: 'v', dir: 'desc' });
    expect(ariaSort({ key: 'v', dir: 'asc' }, 'v')).toBe('ascending');
    expect(ariaSort({ key: 'v', dir: 'asc' }, 'coin')).toBe('none');
    expect(ariaSort(null, 'v')).toBe('none');
  });

  it('moves the row cursor within the table', () => {
    expect(rowTarget('ArrowDown', 3, 10)).toBe(4);
    expect(rowTarget('ArrowUp', 0, 10)).toBe(0);
    expect(rowTarget('PageDown', 3, 10)).toBe(9);
    expect(rowTarget('End', 3, 10)).toBe(9);
    expect(rowTarget('Home', 3, 10)).toBe(0);
    expect(rowTarget('Enter', 3, 10)).toBeNull();
  });
});

describe('summarize', () => {
  it('gives the range, extremes and the first and last values in time order', () => {
    expect(
      summarize([
        { time: 3_000, value: 4 },
        { time: 1_000, value: 2 },
        { time: 2_000, value: -1 },
        { time: 4_000, value: Number.NaN },
      ]),
    ).toEqual({ from: 1_000, to: 3_000, min: -1, max: 4, first: 2, last: 4 });
  });

  it('is null without points', () => {
    expect(summarize([])).toBeNull();
  });
});

describe('toSeries', () => {
  it('converts to seconds, orders by time and keeps the last value per second', () => {
    expect(
      toSeries([
        { time: 120_500, value: 3 },
        { time: 60_000, value: 1 },
        { time: 120_000, value: 2 },
        { time: 180_000, value: Number.NaN },
      ]),
    ).toEqual([
      { time: 60, value: 1 },
      { time: 120, value: 3 },
    ]);
  });
});
