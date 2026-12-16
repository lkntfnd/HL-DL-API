import type { components } from '../../api/schema';

export type PolyTrader = components['schemas']['PolyTrader'];
export type LeaderKey = 'rank' | 'name' | 'pnl' | 'volume';
export type SortDir = 'asc' | 'desc';

export function sortLeaders(
  rows: readonly PolyTrader[],
  key: LeaderKey,
  dir: SortDir,
): PolyTrader[] {
  const sign = dir === 'asc' ? 1 : -1;
  const value = (r: PolyTrader): number | string =>
    key === 'name' ? (r.name?.trim() || r.wallet).toLowerCase() : r[key];
  return [...rows].sort((a, b) => {
    const x = value(a);
    const y = value(b);
    const cmp = x < y ? -1 : x > y ? 1 : 0;
    return cmp !== 0 ? sign * cmp : a.rank - b.rank;
  });
}

export function nextSort(
  current: { key: LeaderKey; dir: SortDir },
  key: LeaderKey,
): { key: LeaderKey; dir: SortDir } {
  if (current.key === key) return { key, dir: current.dir === 'asc' ? 'desc' : 'asc' };
  return { key, dir: key === 'name' || key === 'rank' ? 'asc' : 'desc' };
}
