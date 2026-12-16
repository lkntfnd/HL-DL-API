import { describe, expect, it } from 'vitest';
import { nextSort, sortLeaders, type PolyTrader } from './leaders';

const rows: PolyTrader[] = [
  { wallet: '0xb', name: 'Bravo', pnl: 5, volume: 100, rank: 2 },
  { wallet: '0xa', pnl: 9, volume: 50, rank: 1 },
  { wallet: '0xc', name: 'charlie', pnl: -3, volume: 70, rank: 3 },
];
const ranks = (r: PolyTrader[]) => r.map((x) => x.rank);

describe('sortLeaders', () => {
  it('sorts by each key and direction', () => {
    expect(ranks(sortLeaders(rows, 'rank', 'asc'))).toEqual([1, 2, 3]);
    expect(ranks(sortLeaders(rows, 'pnl', 'desc'))).toEqual([1, 2, 3]);
    expect(ranks(sortLeaders(rows, 'pnl', 'asc'))).toEqual([3, 2, 1]);
    expect(ranks(sortLeaders(rows, 'volume', 'desc'))).toEqual([2, 3, 1]);
    expect(ranks(sortLeaders(rows, 'name', 'asc'))).toEqual([1, 2, 3]);
  });
});

describe('nextSort', () => {
  it('toggles on the same key and picks a default on a new one', () => {
    expect(nextSort({ key: 'pnl', dir: 'desc' }, 'pnl')).toEqual({ key: 'pnl', dir: 'asc' });
    expect(nextSort({ key: 'pnl', dir: 'desc' }, 'volume')).toEqual({ key: 'volume', dir: 'desc' });
    expect(nextSort({ key: 'pnl', dir: 'desc' }, 'name')).toEqual({ key: 'name', dir: 'asc' });
  });
});
