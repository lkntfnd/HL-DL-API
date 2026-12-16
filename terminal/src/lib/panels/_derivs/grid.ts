export interface GridColumn {
  key: string;
  label: string;
  width: string;
  numeric?: boolean;
  sortable?: boolean;
  rowHeader?: boolean;
  title?: string;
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
  return target === undefined ? null : Math.min(Math.max(target, 0), count - 1);
}
