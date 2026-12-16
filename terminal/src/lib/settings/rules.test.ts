import { describe, expect, it } from 'vitest';
import type { NotifyRule } from '../api/notify';
import { checkRows, ruleRows } from './rules';

const stored: NotifyRule = {
  kind: 'whale_trade',
  enabled: true,
  min_usd: 750000,
  coins: ['BTC', 'xyz:TSLA'],
  max_distance_pct: null,
  cooldown_secs: 120,
  channels: ['discord'],
};

describe('rule rows', () => {
  it('lists every kind in a fixed order and fills missing kinds with disabled defaults', () => {
    const rows = ruleRows([stored]);
    expect(rows.map((r) => r.kind)).toEqual([
      'liquidation',
      'whale_trade',
      'position_change',
      'near_liquidation',
      'hlp_flip',
      'funding',
    ]);
    expect(rows[1]).toEqual({
      kind: 'whale_trade',
      enabled: true,
      minUsd: '750000',
      coins: 'BTC, xyz:TSLA',
      distance: '',
      cooldown: '120',
      channels: { telegram: false, discord: true },
    });
    expect(rows[3]).toMatchObject({ enabled: false, minUsd: '1000000', distance: '2' });
  });

  it('turns rows back into the rules the server stored', () => {
    const checked = checkRows(ruleRows([stored]));
    expect(checked.ok && checked.rules[1]).toEqual(stored);
  });

  it('reads separators in amounts and normalizes coins', () => {
    const rows = ruleRows([]);
    rows[0] = { ...rows[0]!, minUsd: '250,000', coins: 'btc eth', cooldown: '60' };
    const checked = checkRows(rows);
    expect(checked.ok && checked.rules[0]).toMatchObject({
      min_usd: 250000,
      coins: ['BTC', 'ETH'],
      cooldown_secs: 60,
    });
  });

  it('names each bad field of a row', () => {
    const rows = ruleRows([]);
    rows[3] = { ...rows[3]!, minUsd: '-5', coins: 'BTC-PERP', distance: '90', cooldown: '1.5' };
    const checked = checkRows(rows);
    expect(checked.ok ? null : Object.keys(checked.errors.get('near_liquidation') ?? {})).toEqual([
      'minUsd',
      'coins',
      'distance',
      'cooldown',
    ]);
  });
});
