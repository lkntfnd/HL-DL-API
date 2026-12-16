import { describe, expect, it } from 'vitest';
import { positionsInBand, type LabeledPosition } from '../_market/band-positions';
import { printsInBar, printWallets, type ChartEvent } from './prints';

const A = '0x' + 'a'.repeat(40);
const B = '0x' + 'b'.repeat(40);

const liq = (
  exchange: 'hyperliquid' | 'binance' | 'okx',
  notional: number,
  time: number,
  user?: string,
): ChartEvent => ({
  kind: 'liq',
  side: 'long',
  notional,
  time,
  px: 100,
  sz: notional / 100,
  exchange,
  ...(user ? { user } : {}),
});

describe('marker prints', () => {
  const events: ChartEvent[] = [
    liq('binance', 40_000, 60_500),
    liq('hyperliquid', 90_000, 61_000, A),
    { kind: 'whale', side: 'buy', notional: 250_000, time: 119_999, px: 101, sz: 2475, buyer: A },
    liq('hyperliquid', 10_000, 120_000, B),
    liq('okx', 5_000, 59_999),
  ];

  it('groups the prints of one bar, largest first', () => {
    expect(printsInBar(events, 60, 60_000).map((p) => [p.venue, p.event.notional])).toEqual([
      ['Hyperliquid', 250_000],
      ['Hyperliquid', 90_000],
      ['Binance', 40_000],
    ]);
    expect(printsInBar(events, 0, 60_000).map((p) => p.venue)).toEqual(['OKX']);
    expect(printsInBar(events, 300, 60_000)).toEqual([]);
  });

  it('names the liquidated wallet only for Hyperliquid', () => {
    expect(printWallets(events[1]!)).toEqual([{ kind: 'address', role: 'liquidated', address: A }]);
    expect(printWallets(events[0]!)).toEqual([
      { kind: 'missing', text: 'Binance does not publish the wallet' },
    ]);
    expect(printWallets(liq('okx', 1, 1))).toEqual([
      { kind: 'missing', text: 'OKX does not publish the wallet' },
    ]);
    expect(printWallets(liq('hyperliquid', 1, 1))).toEqual([
      { kind: 'missing', text: 'Hyperliquid did not name the wallet for this print' },
    ]);
  });

  it('lists buyer and seller of a whale trade, saying which is unknown', () => {
    expect(printWallets(events[2]!)).toEqual([
      { kind: 'address', role: 'buyer', address: A },
      { kind: 'missing', text: 'Seller not known' },
    ]);
  });
});

describe('positions in a liquidation band', () => {
  const pos = (
    address: string,
    coin: string,
    notional: number,
    liquidation_px?: number,
    side: 'long' | 'short' = 'long',
  ): LabeledPosition => ({
    address,
    coin,
    side,
    size: 1,
    entry_px: 100,
    notional,
    unrealized_pnl: 0,
    updated: 0,
    label: null,
    tags: [],
    ...(liquidation_px === undefined ? {} : { liquidation_px }),
  });

  it('keeps the coin, the half-open price range and one row per wallet and side, largest first', () => {
    const list = [
      pos(A, 'BTC', 5_000, 95),
      pos(B, 'BTC', 9_000, 95.5),
      pos(A, 'BTC', 5_000, 95),
      pos(B, 'BTC', 7_000, 96),
      pos(A, 'ETH', 50_000, 95.2),
      pos(A, 'BTC', 1_000),
      pos(A, 'BTC', 2_000, 95.1, 'short'),
    ];
    expect(
      positionsInBand(list, 'BTC', { low: 95, high: 96 }).map((p) => [
        p.address.slice(2, 3),
        p.side,
        p.notional,
      ]),
    ).toEqual([
      ['b', 'long', 9_000],
      ['a', 'long', 5_000],
      ['a', 'short', 2_000],
    ]);
  });
});
