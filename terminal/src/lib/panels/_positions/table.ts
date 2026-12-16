export type SortDir = 'asc' | 'desc';
export type SortValue = number | string | null;

export function sortBy<T>(
  rows: readonly T[],
  value: (row: T) => SortValue,
  dir: SortDir,
  tie: (a: T, b: T) => number,
): T[] {
  const sign = dir === 'asc' ? 1 : -1;
  return [...rows].sort((a, b) => {
    const x = value(a);
    const y = value(b);
    if (x === null || y === null) return x === y ? tie(a, b) : x === null ? 1 : -1;
    const order = typeof x === 'string' ? x.localeCompare(String(y)) : x - (y as number);
    return sign * order || tie(a, b);
  });
}

export function nextSort<K extends string>(
  current: { key: K; dir: SortDir },
  key: K,
  firstDir: SortDir,
): { key: K; dir: SortDir } {
  if (current.key !== key) return { key, dir: firstDir };
  return { key, dir: current.dir === 'asc' ? 'desc' : 'asc' };
}

export function ariaSort<K extends string>(
  current: { key: K; dir: SortDir },
  key: K,
): 'ascending' | 'descending' | 'none' {
  if (current.key !== key) return 'none';
  return current.dir === 'asc' ? 'ascending' : 'descending';
}

const PAGE = 20;

export function rowTarget(key: string, index: number, count: number): number | null {
  const moves: Record<string, number> = {
    ArrowDown: index + 1,
    ArrowUp: index - 1,
    PageDown: index + PAGE,
    PageUp: index - PAGE,
    Home: 0,
    End: count - 1,
  };
  const target = moves[key];
  if (target === undefined || count === 0) return null;
  return Math.min(Math.max(target, 0), count - 1);
}
