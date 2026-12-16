import { describe, expect, it } from 'vitest';
import { rankRows, shortAddress, signalEndpoint, sortSignals, walletName } from './signals';

describe('signal windows', () => {
  it('maps each window to its endpoint', () => {
    expect(signalEndpoint('10m')).toBe('/api/smart_money/signals_10m.json');
    expect(signalEndpoint('1h')).toBe('/api/smart_money/signals_1h.json');
    expect(signalEndpoint('24h')).toBe('/api/smart_money/signals_24h.json');
  });
});

describe('sortSignals', () => {
  const sig = (
    coin: string,
    smart: number,
    dumb: number,
    signal: 'accumulating' | 'distributing' | 'mixed',
  ) => ({
    coin,
    smart_net_usd: smart * 2,
    smart_net_change_usd: smart,
    dumb_net_usd: dumb * 2,
    dumb_net_change_usd: dumb,
    smart_long_wallets: 1,
    smart_short_wallets: 0,
    signal,
  });
  const rows = [
    sig('BTC', 3e5, 0, 'accumulating'),
    sig('ETH', -5e5, 1e5, 'distributing'),
    sig('SOL', 1e5, 2e5, 'mixed'),
  ];

  it('sorts by change size, net position and signal', () => {
    expect(sortSignals(rows, 'smartChange', 'desc').map((r) => r.coin)).toEqual([
      'ETH',
      'BTC',
      'SOL',
    ]);
    expect(sortSignals(rows, 'smartNet', 'desc').map((r) => r.coin)).toEqual(['BTC', 'SOL', 'ETH']);
    expect(sortSignals(rows, 'signal', 'desc').map((r) => r.coin)).toEqual(['BTC', 'SOL', 'ETH']);
    expect(sortSignals(rows, 'dumbChange', 'asc').map((r) => r.coin)).toEqual([
      'BTC',
      'ETH',
      'SOL',
    ]);
  });
});

describe('wallet rankings', () => {
  const address = '0x0123456789abcdef0123456789abcdef01234567';
  const trader = (addr: string, label: string | null, name?: string) => ({
    address: addr,
    ...(name === undefined ? {} : { display_name: name }),
    account_value: 5e6,
    pnl_day: 1,
    pnl_week: 1,
    pnl_month: 1.5e6,
    pnl_all_time: 9e6,
    roi_day: 0,
    roi_week: 0,
    roi_month: 0.3,
    roi_all_time: 1.8,
    volume_month: 1,
    label,
    tags: ['smart' as const],
  });

  it('names a wallet by label, then display name, then short address', () => {
    expect(shortAddress(address)).toBe('0x0123…4567');
    expect(walletName(trader(address, 'desk', 'trader'))).toBe('desk');
    expect(walletName(trader(address, null, 'trader'))).toBe('trader');
    expect(walletName(trader(address, null))).toBe('0x0123…4567');
  });

  it('joins tracked net positions from the leaderboard', () => {
    const other = '0x00000000000000000000000000000000000000aa';
    const rows = rankRows([trader(address, null, 'a'), trader(other, null, 'b')], {
      count: 1,
      data: [
        {
          ...trader(address.toUpperCase().replace('0X', '0x'), null),
          rank: 1,
          positions: {
            tracked: true,
            count: 1,
            long_usd: 8e5,
            short_usd: 4e5,
            net_usd: 4e5,
            unrealized_pnl: 0,
            top: [],
            updated: 1,
          },
        },
      ],
      updated: 1,
    });
    expect(rows.map((r) => [r.rank, r.name, r.roiMonthPct, r.netUsd])).toEqual([
      [1, 'a', 30, 4e5],
      [2, 'b', 30, null],
    ]);
  });
});
