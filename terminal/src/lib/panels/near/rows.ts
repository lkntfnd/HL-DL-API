import type { components } from '../../api/schema';
import { toRow, type PosRow } from '../pos/rows';
import { sortBy, type SortValue } from '../_positions/table';
import type { NearSettings, NearSortKey } from './def';

type NearPosition = components['schemas']['LabeledPosition'] & {
  distance_to_liq_pct: number | null;
};

export function nearRows(
  data: readonly NearPosition[],
  filter: { side: NearSettings['side']; coin: string | null },
): PosRow[] {
  const rows: PosRow[] = [];
  for (const p of data) {
    if (filter.side !== 'all' && p.side !== filter.side) continue;
    if (filter.coin !== null && p.coin !== filter.coin) continue;
    const row = toRow(p);
    rows.push(p.distance_to_liq_pct === null ? row : { ...row, distance: p.distance_to_liq_pct });
  }
  return rows;
}

const VALUE: Record<NearSortKey, (r: PosRow) => SortValue> = {
  distance: (r) => r.distance,
  notional: (r) => r.notional,
  coin: (r) => r.coin,
  wallet: (r) => r.identity.label ?? r.address,
  leverage: (r) => r.leverage,
};

export function sortNear(rows: readonly PosRow[], key: NearSortKey, dir: 'asc' | 'desc'): PosRow[] {
  return sortBy(
    rows,
    VALUE[key],
    dir,
    (a, b) => b.notional - a.notional || a.key.localeCompare(b.key),
  );
}

export const HOURS: Record<NearSettings['hours'], number> = { '1h': 1, '6h': 6, '24h': 24 };
