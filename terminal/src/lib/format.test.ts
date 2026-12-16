import { describe, expect, it } from 'vitest';
import {
  age,
  direction,
  fundingRate,
  price,
  signedPercent,
  signedSize,
  signedUsd,
  size,
  usd,
  utcDateTime,
  utcTime,
} from './format';

describe('usd', () => {
  it.each([
    [0, '$0'],
    [512, '$512'],
    [12.5, '$12.50'],
    [950_000, '$950K'],
    [999_400, '$999K'],
    [999_999, '$1.00M'],
    [1_234_567, '$1.23M'],
    [45_600_000, '$45.6M'],
    [3.1e9, '$3.10B'],
    [-4_500_000, '−$4.50M'],
    [null, '--'],
    [Number.NaN, '--'],
  ])('%s -> %s', (input, expected) => {
    expect(usd(input)).toBe(expected);
  });
});

describe('signedUsd', () => {
  it.each([
    [180_000, '+$180K'],
    [-300_000, '−$300K'],
    [0, '$0'],
  ])('%s -> %s', (input, expected) => {
    expect(signedUsd(input)).toBe(expected);
  });
});

describe('signedPercent', () => {
  it.each([
    [2.4, 2, '+2.40%'],
    [-0.8, 2, '−0.80%'],
    [0, 2, '0.00%'],
    [-0.001, 2, '0.00%'],
    [33.333, 1, '+33.3%'],
  ])('%s with %s decimals -> %s', (input, decimals, expected) => {
    expect(signedPercent(input, decimals)).toBe(expected);
  });
});

describe('fundingRate', () => {
  it('shows an hourly fraction as a signed percent with four decimals', () => {
    expect(fundingRate(0.0000125)).toBe('+0.0013%');
    expect(fundingRate(-0.0001)).toBe('−0.0100%');
    expect(fundingRate(null)).toBe('--');
  });
});

describe('price', () => {
  it.each([
    [100_000.5, '100,001'],
    [4000.12, '4,000.1'],
    [210.534, '210.53'],
    [12.34567, '12.346'],
    [1.5, '1.5000'],
    [0.41234, '0.41234'],
    [0.000012345, '0.00001235'],
    [0, '0.00'],
  ])('%s -> %s', (input, expected) => {
    expect(price(input)).toBe(expected);
  });
});

describe('size', () => {
  it.each([
    [0.25, '0.2500'],
    [12.5, '12.50'],
    [2_500, '2,500'],
    [1_250_000, '1.25M'],
    [-40, '−40.00'],
  ])('%s -> %s', (input, expected) => {
    expect(size(input)).toBe(expected);
  });

  it('signs sizes for direction', () => {
    expect(signedSize(5)).toBe('+5.00');
    expect(signedSize(-100)).toBe('−100.00');
  });
});

describe('time', () => {
  const t = Date.UTC(2025, 11, 16, 13, 5, 9);

  it('formats UTC clock time and date time', () => {
    expect(utcTime(t)).toBe('13:05:09');
    expect(utcDateTime(t)).toBe('2025-12-16 13:05:09');
  });

  it.each([
    [0, '0s'],
    [59_000, '59s'],
    [60_000, '1m'],
    [3_599_000, '59m'],
    [3_600_000, '1h'],
    [47 * 3_600_000, '47h'],
    [72 * 3_600_000, '3d'],
    [-5_000, '0s'],
  ])('age of %s ms -> %s', (elapsed, expected) => {
    expect(age(t - elapsed, t)).toBe(expected);
  });
});

describe('direction', () => {
  it('names the direction of a change', () => {
    expect([direction(1), direction(-2), direction(0), direction(null)]).toEqual([
      'up',
      'down',
      'flat',
      'flat',
    ]);
  });
});
