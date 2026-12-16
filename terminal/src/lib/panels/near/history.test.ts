import { describe, expect, it } from 'vitest';
import { buildSeries, linePath, nearestIndex, niceCeil } from './history';

const MIN = 60_000;
function snap(address: string, minute: number, d: number) {
  return {
    time: minute * MIN,
    address,
    coin: 'BTC',
    side: 'long' as const,
    size: 1,
    notional: 100_000,
    entry_px: 1,
    mark_px: 1,
    liquidation_px: 1,
    distance_pct: d,
  };
}

describe('buildSeries', () => {
  const data = [
    snap('0xa', 3, 4),
    snap('0xb', 1, 1),
    snap('0xA', 1, 6),
    snap('0xa', 2, 5),
    snap('0xa', 10, 2.5),
    snap('0xa', 11, 3),
  ];

  it('keeps one wallet, orders by time, and breaks the line at gaps over three minutes', () => {
    const s = buildSeries(data, '0xa');
    expect(s.points.map((p) => [p.t / MIN, p.d])).toEqual([
      [1, 6],
      [2, 5],
      [3, 4],
      [10, 2.5],
      [11, 3],
    ]);
    expect(s.segments.map((seg) => seg.map((p) => p.t / MIN))).toEqual([
      [1, 2, 3],
      [10, 11],
    ]);
    expect(s.closest).toEqual({ t: 10 * MIN, d: 2.5 });
    expect(s.last).toEqual({ t: 11 * MIN, d: 3 });
  });

  it('is empty for an unknown wallet', () => {
    expect(buildSeries(data, '0xc')).toEqual({
      points: [],
      segments: [],
      closest: null,
      last: null,
    });
  });
});

describe('chart scale helpers', () => {
  it.each([
    [0, 1],
    [0.7, 1],
    [1.3, 2],
    [2.1, 2.5],
    [4.2, 5],
    [7, 10],
    [13, 20],
  ])('niceCeil(%s) = %s', (v, expected) => {
    expect(niceCeil(v)).toBe(expected);
  });

  it('draws a path through the scaled points', () => {
    const scale = { x: (t: number) => t / 10, y: (d: number) => 100 - d * 10 };
    expect(
      linePath(
        [
          { t: 0, d: 1 },
          { t: 55, d: 2.25 },
        ],
        scale,
      ),
    ).toBe('M0.0,90.0L5.5,77.5');
  });

  it('finds the nearest point in time, preferring the earlier on a tie', () => {
    const pts = [10, 20, 40].map((t) => ({ t, d: 0 }));
    expect(nearestIndex(pts, 0)).toBe(0);
    expect(nearestIndex(pts, 15)).toBe(0);
    expect(nearestIndex(pts, 16)).toBe(1);
    expect(nearestIndex(pts, 31)).toBe(2);
    expect(nearestIndex(pts, 99)).toBe(2);
    expect(nearestIndex([], 5)).toBe(-1);
  });
});
