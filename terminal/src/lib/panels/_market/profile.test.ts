import { describe, expect, it } from 'vitest';
import {
  bucketIndexAt,
  bucketReadout,
  coveredMinutes,
  describeBucket,
  parseProfile,
  profileStats,
  rebin,
} from './profile';

const raw = {
  coin: 'BTC',
  window: '1h',
  mark: 102.4,
  bucket_size: 1,
  rows: [
    { price: 103, buy_usd: 10, sell_usd: 5 },
    { price: 100, buy_usd: 6, sell_usd: 4 },
    { price: 101, buy_usd: 5, sell_usd: 15 },
    { price: 102, buy_usd: 30, sell_usd: 20 },
    { price: 104, buy_usd: 5, sell_usd: 0 },
    { price: 'x', buy_usd: 1, sell_usd: 1 },
  ],
};

describe('volume profile', () => {
  const profile = parseProfile(raw);

  it('parses rows price-ascending and drops malformed rows', () => {
    expect(profile.rows.map((r) => r.price)).toEqual([100, 101, 102, 103, 104]);
    expect(profile.mark).toBe(102.4);
    expect(profile.bucketSize).toBe(1);
  });

  it('refuses a body without rows or a bucket size', () => {
    expect(() => parseProfile({ rows: [] })).toThrow('positive bucket_size');
    expect(() => parseProfile(null)).toThrow('expected an object');
  });

  it('finds the point of control and grows the value area toward heavier neighbours', () => {
    expect(profileStats(profile.rows)).toEqual({
      total: 100,
      maxRow: 50,
      poc: 2,
      vaLow: 1,
      vaHigh: 2,
    });
  });

  it('takes the upper neighbour on a tie and the first of equal maxima as the POC', () => {
    const rows = [10, 30, 30, 10].map((v, i) => ({ price: i, buyUsd: v, sellUsd: 0 }));
    expect(profileStats(rows)).toEqual({ total: 80, maxRow: 30, poc: 1, vaLow: 1, vaHigh: 2 });
  });

  it('has no POC when there is no volume', () => {
    expect(profileStats([{ price: 1, buyUsd: 0, sellUsd: 0 }])).toEqual({
      total: 0,
      maxRow: 0,
      poc: -1,
      vaLow: -1,
      vaHigh: -1,
    });
  });

  it.each([
    [99.9, -1],
    [100, 0],
    [101.5, 1],
    [104.99, 4],
    [105, -1],
  ])('price %s falls in bucket %s', (price, index) => {
    expect(bucketIndexAt(profile, price)).toBe(index);
  });

  it('reads buy, sell, net and share of a bucket', () => {
    expect(bucketReadout(profile, 1, 100)).toEqual({
      low: 101,
      high: 102,
      buyUsd: 5,
      sellUsd: 15,
      netUsd: -10,
      share: 0.2,
    });
    expect(bucketReadout(profile, 9, 100)).toBeNull();
  });

  it('describes a bucket in words for screen readers', () => {
    const fmt = { price: (v: number) => v.toFixed(0), usd: (v: number) => `$${v}` };
    expect(describeBucket(bucketReadout(profile, 1, 100)!, fmt)).toBe(
      "101 to 102: bought $5, sold $15, net -$10, 20.0% of the window's volume.",
    );
  });

  it('merges buckets in runs on a grid anchored at the lowest bucket', () => {
    const merged = rebin(profile, 2);
    expect(merged.bucketSize).toBe(2);
    expect(merged.rows).toEqual([
      { price: 100, buyUsd: 11, sellUsd: 19 },
      { price: 102, buyUsd: 40, sellUsd: 25 },
      { price: 104, buyUsd: 5, sellUsd: 0 },
    ]);
    expect(bucketIndexAt(merged, 103.5)).toBe(1);
    expect(rebin(profile, 1)).toBe(profile);
    expect(profile.rows[0]).toEqual({ price: 100, buyUsd: 6, sellUsd: 4 });
  });
});

describe('profile coverage', () => {
  const HOUR = 3_600_000;
  const now = 10 * HOUR;
  const at = (coveredFrom: unknown) =>
    parseProfile({ bucket_size: 1, rows: [], covered_from: coveredFrom });

  it('reads covered_from, and null when absent', () => {
    expect(at(now - HOUR).coveredFrom).toBe(now - HOUR);
    expect(at(undefined).coveredFrom).toBeNull();
  });

  it('counts the covered minutes of a window still filling', () => {
    expect(coveredMinutes(at(now - 7 * 60_000 - 30_000), 4 * HOUR, now)).toBe(7);
  });

  it('says nothing once the window is covered or holds no data', () => {
    expect(coveredMinutes(at(now - 4 * HOUR + 30_000), 4 * HOUR, now)).toBeNull();
    expect(coveredMinutes(at(null), 4 * HOUR, now)).toBeNull();
  });
});
