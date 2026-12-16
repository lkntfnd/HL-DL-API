import { describe, expect, it } from 'vitest';
import { rangeChange, sortChanges } from './series';

const point = (time: number, usd: number, mark: number) => ({
  time,
  open_interest: usd / mark,
  open_interest_usd: usd,
  funding: 0.00001,
  mark_px: mark,
});

describe('rangeChange', () => {
  it('compares the last sample with the first', () => {
    expect(rangeChange([point(1, 1e8, 100), point(2, 1.1e8, 95), point(3, 1.2e8, 110)])).toEqual({
      toUsd: 1.2e8,
      changeUsd: 2e7,
      changePct: 19.999999999999996,
      priceChangePct: 10.000000000000009,
    });
    expect(rangeChange([point(1, 1e8, 100)])).toBeNull();
    expect(rangeChange([point(1, 0, 0), point(2, 5, 1)])?.changePct).toBeNull();
  });
});

describe('sortChanges', () => {
  const rows = [
    {
      coin: 'BTC',
      from_usd: 9e7,
      to_usd: 1.2e8,
      change_usd: 3e7,
      change_pct: 33.3,
      price_change_pct: 1,
    },
    {
      coin: 'ETH',
      from_usd: 8e7,
      to_usd: 4e7,
      change_usd: -4e7,
      change_pct: -50,
      price_change_pct: -2,
    },
    {
      coin: 'SOL',
      from_usd: 1e7,
      to_usd: 1.5e7,
      change_usd: 5e6,
      change_pct: 50,
      price_change_pct: 3,
    },
  ];
  const coins = (key: Parameters<typeof sortChanges>[1], dir: 'asc' | 'desc') =>
    sortChanges(rows, key, dir).map((r) => r.coin);

  it('sorts by change size, percent, price change and level', () => {
    expect(coins('abs', 'desc')).toEqual(['ETH', 'BTC', 'SOL']);
    expect(coins('pct', 'desc')).toEqual(['SOL', 'BTC', 'ETH']);
    expect(coins('price', 'asc')).toEqual(['ETH', 'BTC', 'SOL']);
    expect(coins('to', 'desc')).toEqual(['BTC', 'ETH', 'SOL']);
  });
});
