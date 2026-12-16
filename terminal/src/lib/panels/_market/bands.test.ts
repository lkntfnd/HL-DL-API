import { describe, expect, it } from 'vitest';
import {
  bandAt,
  bandIndexAt,
  buildLadder,
  cumulativeLabel,
  describeBand,
  levelsQuery,
} from './bands';
import { bandAlpha, heatScale } from './heat';

describe('levels query rounding', () => {
  it.each([
    [0.12, 20, 0.1, 20],
    [0.5, 0.2, 0.5, 1],
    [9, 3, 3, 3],
    [0.07, 50.4, 0.1, 50],
    [Number.NaN, Number.NaN, 0.5, 20],
  ])('band %s range %s -> band %s range %s', (band, range, bandPct, rangePct) => {
    expect(levelsQuery(band, range)).toEqual({ band_pct: bandPct, range_pct: rangePct });
  });
});

describe('liquidation ladder', () => {
  const level = (low: number, long: number, short: number) => ({
    price_low: low,
    price_high: low + 0.5,
    long_usd: long,
    short_usd: short,
    positions: 1,
  });
  const ladder = buildLadder(100, 0.5, 2, [
    level(98.5, 1000, 0),
    level(99.5, 500, 0),
    level(100.5, 0, 2000),
    level(101.5, 0, 300),
  ]);

  it('fills empty bands across the whole range', () => {
    expect(ladder.bands.map((b) => [b.low, b.high])).toEqual([
      [98, 98.5],
      [98.5, 99],
      [99, 99.5],
      [99.5, 100],
      [100, 100.5],
      [100.5, 101],
      [101, 101.5],
      [101.5, 102],
    ]);
  });

  it('accumulates longs down from the mark and shorts up from it', () => {
    expect(ladder.bands.map((b) => [b.side, b.cum])).toEqual([
      ['below', 1500],
      ['below', 1500],
      ['below', 500],
      ['below', 500],
      ['above', 0],
      ['above', 2000],
      ['above', 2000],
      ['above', 2300],
    ]);
    expect(ladder.maxCum).toBe(2300);
    expect(ladder.maxBandUsd).toBe(2000);
  });
});

describe('band lookup', () => {
  const level = (low: number, long: number, short: number) => ({
    price_low: low,
    price_high: low + 0.5,
    long_usd: long,
    short_usd: short,
    positions: 2,
  });
  const ladder = buildLadder(100, 0.5, 2, [
    level(98.5, 1000, 0),
    level(99.5, 500, 0),
    level(100.5, 0, 2000),
    level(101.5, 0, 300),
  ]);

  it.each([
    [98, 0],
    [98.49, 0],
    [98.5, 1],
    [99.7, 3],
    [100.75, 5],
    [101.99, 7],
    [102, -1],
    [97.9, -1],
    [Number.NaN, -1],
  ])('price %s is in band %s', (p, index) => {
    expect(bandIndexAt(ladder, p)).toBe(index);
  });

  it('reads the band under the price with its cumulative sum from the mark', () => {
    expect(bandAt(ladder, 98.7)).toEqual({
      low: 98.5,
      high: 99,
      longUsd: 1000,
      shortUsd: 0,
      positions: 2,
      side: 'below',
      cum: 1500,
    });
    expect(bandAt(ladder, 101.7)?.cum).toBe(2300);
    expect(bandAt(ladder, 103)).toBeNull();
  });

  it('describes a band in words for the readout and screen readers', () => {
    const fmt = { price: (v: number) => v.toFixed(1), usd: (v: number) => `$${v}` };
    expect(describeBand(bandAt(ladder, 100.7)!, fmt)).toBe(
      '100.5 to 101.0: longs $0, shorts $2000, 2 positions. $2000 of shorts liquidate between the mark and here.',
    );
    expect(cumulativeLabel(bandAt(ladder, 99)!)).toBe('LONGS TO HERE');
    expect(cumulativeLabel(bandAt(ladder, 101)!)).toBe('SHORTS TO HERE');
  });
});

describe('heat scale', () => {
  const scale = heatScale(1_000_000);
  it.each([
    [1_000_000, 6],
    [2_000_000, 6],
    [300_000, 5],
    [100_000, 4],
    [10_000, 2],
    [1_000, 1],
    [10, 1],
    [0, 0],
  ])('%s USD -> step %s', (usd, step) => {
    expect(scale.step(usd)).toBe(step);
  });

  it('spans three decades below the largest band', () => {
    expect(scale.floor).toBe(1_000);
    expect(heatScale(0).step(500)).toBe(0);
  });
});

describe('band alpha', () => {
  it.each([
    [1, 0.06],
    [2, 0.095],
    [3, 0.151],
    [4, 0.239],
    [5, 0.379],
    [6, 0.6],
    [9, 0.6],
  ])('step %s -> alpha %s', (step, alpha) => {
    expect(bandAlpha(step)).toBeCloseTo(alpha, 3);
  });
});
