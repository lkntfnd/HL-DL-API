const PAGE = 10;

export function navTarget(key: string, index: number, count: number): number | null {
  if (count === 0) return null;
  const moves: Record<string, number> = {
    ArrowDown: index + 1,
    ArrowUp: index - 1,
    PageDown: index + PAGE,
    PageUp: index - PAGE,
    Home: 0,
    End: count - 1,
  };
  const target = moves[key];
  return target === undefined ? null : Math.min(Math.max(target, 0), count - 1);
}

export function rowKeydown(e: KeyboardEvent, onEnter?: () => void): void {
  if (e.altKey || e.ctrlKey || e.metaKey) return;
  const row = e.currentTarget as HTMLTableRowElement;
  const body = row.parentElement as HTMLTableSectionElement;
  const rows = Array.from(body.rows);
  const target = navTarget(e.key, rows.indexOf(row), rows.length);
  if (target !== null) {
    e.preventDefault();
    rows[target]?.focus();
  } else if (e.key === 'Enter' && onEnter) {
    e.preventDefault();
    onEnter();
  }
}
