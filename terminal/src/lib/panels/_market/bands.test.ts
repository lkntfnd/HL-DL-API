import { describe, expect, it } from 'vitest';
import { buildLadder, levelsQuery } from './bands';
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
