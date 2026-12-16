import { describe, expect, it } from 'vitest';
import type { components } from '../../api/schema';
import { buildRows, liveChange, sortRows } from './rows';

type PriceRow = components['schemas']['PriceRow'];
type UniverseRow = components['schemas']['UniverseRow'];

function priceRow(mid: number | null, volume: number | null, funding = 0.00001): PriceRow {
  return {
    dex: '',
    mid,
    mark: mid,
    oracle: mid,
    funding,
    open_interest: 1,
    open_interest_usd: 1_000_000,
    volume_24h_usd: volume,
    max_leverage: 20,
    updated: 1,
  };
}

function universeRow(mark: number | null, change: number | null): UniverseRow {
  return {
    dex: '',
    max_leverage: 20,
    has_bars: true,
    has_oi_history: true,
    mark,
    mid: mark,
    change_24h_pct: change,
  };
}

const prices = {
  BTC: priceRow(100_000, 3.1e9),
  ETH: priceRow(4_000, 1.2e9),
  DOGE: priceRow(0.4, null),
  'xyz:TSLA': priceRow(250, 5e6),
};
const universe = {
  BTC: universeRow(100_000, 2.0),
  ETH: universeRow(4_000, -1.0),
  'xyz:TSLA': universeRow(250, null),
};

describe('liveChange', () => {
  it('recomputes the 24h change from a live mid against the price a day ago', () => {
    expect(liveChange(102_000, universeRow(100_000, 2.0))).toBeCloseTo(4.04, 9);
    expect(liveChange(null, universeRow(100_000, 2.0))).toBe(2.0);
    expect(liveChange(100, universeRow(100, null))).toBeNull();
    expect(liveChange(100, undefined)).toBeNull();
  });
});

describe('buildRows and sortRows', () => {
  it('filters by market and prefers live mids', () => {
    const rows = buildRows(prices, universe, { BTC: 101_000 }, 'crypto');
    expect(rows.map((r) => [r.coin, r.mid])).toEqual([
      ['BTC', 101_000],
      ['ETH', 4_000],
      ['DOGE', 0.4],
    ]);
    expect(buildRows(prices, universe, {}, 'hip3').map((r) => r.coin)).toEqual(['xyz:TSLA']);
  });

  it('sorts numbers in either direction and keeps unknown values last', () => {
    const rows = buildRows(prices, universe, {}, 'all');
    expect(sortRows(rows, 'volume', 'desc').map((r) => r.coin)).toEqual([
      'BTC',
      'ETH',
      'xyz:TSLA',
      'DOGE',
    ]);
    expect(sortRows(rows, 'volume', 'asc').map((r) => r.coin)).toEqual([
      'xyz:TSLA',
      'ETH',
      'BTC',
      'DOGE',
    ]);
    expect(sortRows(rows, 'change', 'desc').map((r) => r.coin)).toEqual([
      'BTC',
      'ETH',
      'DOGE',
      'xyz:TSLA',
    ]);
    expect(sortRows(rows, 'coin', 'asc').map((r) => r.coin)).toEqual([
      'BTC',
      'DOGE',
      'ETH',
      'xyz:TSLA',
    ]);
  });
});
