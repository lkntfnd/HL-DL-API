export type SortDir = 'asc' | 'desc';
export interface SortState<K extends string = string> {
  key: K;
  dir: SortDir;
}

export function compareNullable(a: number | null, b: number | null, dir: SortDir): number {
  if (a === null || b === null) return a === b ? 0 : a === null ? 1 : -1;
  return dir === 'asc' ? a - b : b - a;
}

export function sortBy<T>(
  rows: readonly T[],
  value: (row: T) => number | string | null,
  dir: SortDir,
  tie: (row: T) => string,
): T[] {
  return [...rows].sort((x, y) => {
    const a = value(x);
    const b = value(y);
    const order =
      typeof a === 'string' && typeof b === 'string'
        ? (dir === 'asc' ? 1 : -1) * a.localeCompare(b)
        : compareNullable(a as number | null, b as number | null, dir);
    return order || tie(x).localeCompare(tie(y));
  });
}

export function nextSort<K extends string>(
  current: SortState<K>,
  key: K,
  textKeys: readonly K[] = [],
): SortState<K> {
  if (current.key === key) return { key, dir: current.dir === 'asc' ? 'desc' : 'asc' };
  return { key, dir: textKeys.includes(key) ? 'asc' : 'desc' };
}

export function ariaSort(
  current: SortState | null,
  key: string,
): 'ascending' | 'descending' | 'none' {
  if (current === null || current.key !== key) return 'none';
  return current.dir === 'asc' ? 'ascending' : 'descending';
}
