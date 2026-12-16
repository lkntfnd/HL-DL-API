import { describe, expect, it } from 'vitest';
import type { components } from '../../api/schema';
import { filterRows, MIN_NOTIONAL_USD, rowsFromBooks, sortPositions, toRow } from './rows';

type LabeledPosition = components['schemas']['LabeledPosition'];

function pos(
  address: string,
  side: 'long' | 'short',
  notional: number,
  mark: number | undefined,
  liq: number | undefined,
): LabeledPosition {
  return {
    address,
    coin: 'BTC',
    side,
    size: notional / 100_000,
    entry_px: 98_000,
    ...(mark === undefined ? {} : { mark_px: mark }),
    notional,
    unrealized_pnl: side === 'long' ? 1_000 : -1_000,
    leverage: 10,
    ...(liq === undefined ? {} : { liquidation_px: liq }),
    updated: 1,
    label: null,
    tags: ['whale'],
  };
}

const books = [
  {
    longs: [
      pos('0xa', 'long', 500_000, 100_000, 90_000),
      pos('0xb', 'long', 50_000, 100_000, 98_000),
    ],
    shorts: [
      pos('0xc', 'short', 2_000_000, 100_000, 105_000),
      pos('0xd', 'short', 80_000, 100_000, undefined),
    ],
  },
];

describe('POS rows', () => {
  it('maps a labeled position to a row with its distance to liquidation', () => {
    expect(toRow(pos('0xa', 'long', 500_000, 100_000, 90_000))).toEqual({
      key: '0xa|BTC',
      address: '0xa',
      identity: { label: null, tags: ['whale'] },
      coin: 'BTC',
      side: 'long',
      size: 5,
      notional: 500_000,
      entry: 98_000,
      mark: 100_000,
      pnl: 1_000,
      leverage: 10,
      liq: 90_000,
      distance: 10,
      far: false,
      updated: 1,
    });
    expect(toRow(pos('0xd', 'short', 1, undefined, undefined)).distance).toBeNull();
  });

  it('defaults to nearest liquidation first, unknown distance last', () => {
    const rows = sortPositions(rowsFromBooks(books), 'distance', 'asc');
    expect(rows.map((r) => [r.address, r.distance])).toEqual([
      ['0xb', 2],
      ['0xc', 5],
      ['0xa', 10],
      ['0xd', null],
    ]);
  });

  it('filters by side and minimum notional', () => {
    const rows = rowsFromBooks(books);
    expect(filterRows(rows, { side: 'short', minUsd: 0 }).map((r) => r.address)).toEqual([
      '0xc',
      '0xd',
    ]);
    expect(filterRows(rows, { side: 'all', minUsd: 100_000 }).map((r) => r.address)).toEqual([
      '0xa',
      '0xc',
    ]);
  });

  it('sorts by notional descending', () => {
    expect(sortPositions(rowsFromBooks(books), 'notional', 'desc').map((r) => r.address)).toEqual([
      '0xc',
      '0xa',
      '0xd',
      '0xb',
    ]);
  });

  it('drops dust positions below the notional floor', () => {
    const rows = rowsFromBooks([
      {
        longs: [pos('0xdust', 'long', 0.44, 100_000, 90_000), pos('0xok', 'long', 100, 100, 90)],
        shorts: [pos('0xedge', 'short', MIN_NOTIONAL_USD - 0.01, 100, 110)],
      },
    ]);
    expect(rows.map((r) => r.address)).toEqual(['0xok']);
  });

  it('shows a liquidation more than 1000% away as far, with no price or distance', () => {
    const row = toRow(pos('0xa', 'long', 5_000, 0.001, 44_840_998_554));
    expect(row.far).toBe(true);
    expect(row.distance).toBeNull();
    expect(row.liq).toBeNull();
    const edge = toRow(pos('0xa', 'long', 5_000, 100, 1_100));
    expect(edge.far).toBe(false);
    expect(edge.distance).toBe(1_000);
    expect(edge.liq).toBe(1_100);
  });
});
