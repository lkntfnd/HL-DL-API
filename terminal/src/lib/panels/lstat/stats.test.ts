import { describe, expect, it } from 'vitest';
import { LIQ_WINDOWS } from './def';
import { longShare, measureOf, windowRows } from './stats';

const totals = (long: number, short: number) => ({
  count: 2,
  total_usd: long + short,
  long_count: 1,
  long_usd: long,
  short_count: 1,
  short_usd: short,
});

function windowOf(long: number, short: number) {
  return {
    ...totals(long, short),
    by_exchange: {
      hyperliquid: totals(long, 0),
      binance: totals(0, short),
      bybit: totals(0, 0),
      okx: totals(0, 0),
    },
    top_coins: [{ coin: 'BTC', ...totals(long, short) }],
  };
}

describe('liquidation stats', () => {
  const stats = {
    exchange: 'all' as const,
    windows: {
      '10m': windowOf(1, 2),
      '1h': windowOf(10, 20),
      '4h': windowOf(30, 30),
      '12h': windowOf(40, 60),
      '24h': windowOf(50, 70),
      '2d': windowOf(60, 80),
      '7d': windowOf(70, 90),
    },
    updated: 1,
  };

  it('lays out every window shortest first with its venues', () => {
    const rows = windowRows(stats);
    expect(rows.map((r) => r.window)).toEqual([...LIQ_WINDOWS]);
    expect(rows[1]?.venues.binance.short_usd).toBe(20);
    expect(rows[1]?.top[0]?.coin).toBe('BTC');
  });

  it('reads the chosen side and the long share', () => {
    expect(measureOf(totals(3, 5), 'total')).toBe(8);
    expect(measureOf(totals(3, 5), 'long')).toBe(3);
    expect(measureOf(totals(3, 5), 'short')).toBe(5);
    expect(longShare(totals(75, 25))).toBe(0.75);
    expect(longShare(totals(0, 0))).toBeNull();
  });
});
