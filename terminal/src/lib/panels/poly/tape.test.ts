import { describe, expect, it } from 'vitest';
import {
  cents,
  filterFills,
  fillKey,
  heatStep,
  heatFraction,
  impliedPercent,
  mergeFills,
  shortWallet,
  traderLabel,
  type PolyTrade,
} from './tape';

const fill = (over: Partial<PolyTrade> = {}): PolyTrade => ({
  wallet: '0xabcdef0123456789abcdef0123456789abcdef01',
  name: 'alice',
  market: 'Will BTC hit 150k in 2026?',
  outcome: 'Yes',
  side: 'buy',
  price: 0.5,
  size: 10_000,
  usd: 5_000,
  time: 1_000,
  tx: '0xtx1',
  ...over,
});

const nameless = ({ name: _name, ...rest }: PolyTrade): PolyTrade => rest;

describe('price formatting', () => {
  it.each([
    [0.5, '50.0'],
    [0.123, '12.3'],
    [0.045, '4.50'],
    [0.0004, '0.04'],
    [0, '0.0'],
    [1, '100.0'],
    [1.2, '--'],
    [-0.1, '--'],
    [Number.NaN, '--'],
  ])('price %s -> %s cents', (price, expected) => {
    expect(cents(price)).toBe(expected);
    expect(impliedPercent(price)).toBe(expected);
  });
});

describe('trader label', () => {
  it('uses the name, else the shortened wallet', () => {
    expect(traderLabel({ name: ' alice ', wallet: '0xabc' })).toBe('alice');
    expect(traderLabel({ name: '  ', wallet: '0xabcdef0123456789abcdef0123456789abcdef01' })).toBe(
      '0xabcd…ef01',
    );
    expect(traderLabel({ wallet: '0xabc' })).toBe('0xabc');
    expect(shortWallet('0xabcdef0123456789abcdef0123456789abcdef01')).toBe('0xabcd…ef01');
  });
});

describe('mergeFills', () => {
  it('dedupes, sorts newest first and caps', () => {
    const a = fill({ time: 1_000 });
    const b = fill({ time: 3_000, tx: '0xtx2' });
    const c = fill({ time: 2_000, tx: '0xtx3' });
    const first = mergeFills([], [a, b], false, 10);
    expect(first.rows.map((r) => r.trade.time)).toEqual([3_000, 1_000]);
    const second = mergeFills(first.rows, [b, c], true, 20);
    expect(second.added.map((r) => r.key)).toEqual([fillKey(c)]);
    expect(second.rows.map((r) => r.trade.time)).toEqual([3_000, 2_000, 1_000]);
    expect(second.added[0]?.live).toBe(true);
    expect(
      mergeFills(second.rows, [fill({ time: 4_000, tx: '0xtx4' })], true, 30, 2).rows.map(
        (r) => r.trade.time,
      ),
    ).toEqual([4_000, 3_000]);
  });

  it('keeps fills of one tx that differ in size', () => {
    const rows = mergeFills([], [fill({ size: 1 }), fill({ size: 2 })], false, 0).rows;
    expect(rows.length).toBe(2);
  });
});

describe('filterFills', () => {
  const rows = mergeFills(
    [],
    [
      fill({ usd: 50_000, time: 3, tx: 'a', market: 'Fed cuts rates in March?', name: 'bob' }),
      fill({ usd: 2_000, time: 2, tx: 'b' }),
      nameless(fill({ usd: 9_000, time: 1, tx: 'c', outcome: 'No' })),
    ],
    false,
    0,
  ).rows;

  it('filters by minimum USD', () => {
    expect(filterFills(rows, { minUsd: 5_000, query: '' }, 10).map((r) => r.trade.tx)).toEqual([
      'a',
      'c',
    ]);
  });

  it('searches market, outcome and trader, case-insensitively', () => {
    const tx = (query: string) =>
      filterFills(rows, { minUsd: 0, query }, 10).map((r) => r.trade.tx);
    expect(tx('FED')).toEqual(['a']);
    expect(tx('bob')).toEqual(['a']);
    expect(tx('btc')).toEqual(['b', 'c']);
    expect(tx(' no ')).toEqual(['c']);
    expect(tx('zzz')).toEqual([]);
  });

  it('honours the row limit', () => {
    expect(filterFills(rows, { minUsd: 0, query: '' }, 2).length).toBe(2);
  });
});

describe('heat scale', () => {
  it.each([
    [500, 0, 1],
    [1_000, 0, 1],
    [10_000, 1 / 3, 2],
    [100_000, 2 / 3, 4],
    [1_000_000, 1, 6],
    [9_000_000, 1, 6],
  ])('%s USD -> %s, step %s', (usd, fraction, step) => {
    expect(heatFraction(usd)).toBeCloseTo(fraction, 3);
    expect(heatStep(usd)).toBe(step);
  });
});
