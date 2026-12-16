import type { components } from '../../api/schema';
import { distanceToLiqPct } from '../_positions/distance';
import { sortBy, type SortValue } from '../_positions/table';
import type { Identity } from '../_positions/wallet';
import type { PosSettings, PosSortKey } from './def';

type LabeledPosition = components['schemas']['LabeledPosition'];
type Book = { longs: LabeledPosition[]; shorts: LabeledPosition[] };

export const MIN_NOTIONAL_USD = 100;
export const MAX_DISTANCE_PCT = 1_000;

export interface PosRow {
  key: string;
  address: string;
  identity: Identity;
  coin: string;
  side: 'long' | 'short';
  size: number;
  notional: number;
  entry: number;
  mark: number | null;
  pnl: number;
  leverage: number | null;
  liq: number | null;
  distance: number | null;
  far: boolean;
  updated: number;
}

export function toRow(p: LabeledPosition): PosRow {
  const distance = distanceToLiqPct(p.mark_px, p.liquidation_px);
  const far = distance !== null && distance > MAX_DISTANCE_PCT;
  return {
    key: `${p.address}|${p.coin}`,
    address: p.address,
    identity: { label: p.label, tags: p.tags },
    coin: p.coin,
    side: p.side,
    size: p.size,
    notional: p.notional,
    entry: p.entry_px,
    mark: p.mark_px ?? null,
    pnl: p.unrealized_pnl,
    leverage: p.leverage ?? null,
    liq: far ? null : (p.liquidation_px ?? null),
    distance: far ? null : distance,
    far,
    updated: p.updated,
  };
}

export function rowsFromBooks(books: Iterable<Book>): PosRow[] {
  const rows: PosRow[] = [];
  for (const book of books) {
    for (const p of [...book.longs, ...book.shorts]) {
      if (p.notional >= MIN_NOTIONAL_USD) rows.push(toRow(p));
    }
  }
  return rows;
}

export function filterRows(
  rows: readonly PosRow[],
  filter: Pick<PosSettings, 'side' | 'minUsd'>,
): PosRow[] {
  return rows.filter(
    (r) => (filter.side === 'all' || r.side === filter.side) && r.notional >= filter.minUsd,
  );
}

const VALUE: Record<PosSortKey, (r: PosRow) => SortValue> = {
  wallet: (r) => r.identity.label ?? r.address,
  coin: (r) => r.coin,
  side: (r) => r.side,
  size: (r) => r.size,
  notional: (r) => r.notional,
  entry: (r) => r.entry,
  mark: (r) => r.mark,
  pnl: (r) => r.pnl,
  leverage: (r) => r.leverage,
  liq: (r) => r.liq,
  distance: (r) => r.distance,
};

export function sortPositions(
  rows: readonly PosRow[],
  key: PosSortKey,
  dir: PosSettings['sortDir'],
): PosRow[] {
  return sortBy(
    rows,
    VALUE[key],
    dir,
    (a, b) => b.notional - a.notional || a.key.localeCompare(b.key),
  );
}
