import { describe, expect, it } from 'vitest';
import { buyShare, coinFlow, cvdLine, deltaBars, flowPoints } from './cvd';

describe('cvd transforms', () => {
  const points = flowPoints([
    { time: 120_000, delta: -50, cvd: 70 },
    { time: 60_000, delta: 120, cvd: 120 },
    { time: 180_000, delta: Number.NaN, cvd: 70 },
    { time: 180_000, delta: 30, cvd: 100 },
  ]);

  it('orders per-minute points and drops non-finite ones', () => {
    expect(points).toEqual([
      { time: 60, delta: 120, cvd: 120 },
      { time: 120, delta: -50, cvd: 70 },
      { time: 180, delta: 30, cvd: 100 },
    ]);
  });

  it('colours delta bars by sign and keeps the value signed', () => {
    expect(deltaBars(points, 'U', 'D')).toEqual([
      { time: 60, value: 120, color: 'U' },
      { time: 120, value: -50, color: 'D' },
      { time: 180, value: 30, color: 'U' },
    ]);
    expect(cvdLine(points).map((p) => p.value)).toEqual([120, 70, 100]);
  });
});

describe('coin flow', () => {
  const row = (coin: string, buy: number, sell: number) => ({
    coin,
    buy_usd: buy,
    sell_usd: sell,
    buy_count: 1,
    sell_count: 1,
    net_usd: buy - sell,
    imbalance: (buy - sell) / (buy + sell || 1),
  });
  const summary = {
    window: '1h' as const,
    total: row('ALL', 400, 100),
    coins: [row('BTC', 300, 100), row('ETH', 0, 0)],
  };

  it('finds the coin and its buy share', () => {
    const btc = coinFlow(summary, 'BTC');
    expect(btc?.net_usd).toBe(200);
    expect(btc && buyShare(btc)).toBe(0.75);
  });

  it('has no share without volume and no row for an unknown coin', () => {
    const eth = coinFlow(summary, 'ETH');
    expect(eth && buyShare(eth)).toBeNull();
    expect(coinFlow(summary, 'SOL')).toBeNull();
    expect(coinFlow(summary, 'BTC')?.coin).toBe('BTC');
  });
});
