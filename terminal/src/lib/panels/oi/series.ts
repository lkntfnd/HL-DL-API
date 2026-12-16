import type { components } from '../../api/schema';
import { sortBy, type SortDir } from '../_derivs/sort';
import type { OiSortKey } from './def';

type OiPoint = components['schemas']['OiPoint'];
type OiChange = components['schemas']['OiChange'];

export interface RangeChange {
  toUsd: number;
  changeUsd: number;
  changePct: number | null;
  priceChangePct: number | null;
}

const pct = (from: number, to: number) => (from > 0 ? (to / from - 1) * 100 : null);

export function rangeChange(points: readonly OiPoint[]): RangeChange | null {
  const first = points[0];
  const last = points[points.length - 1];
  if (!first || !last || points.length < 2) return null;
  return {
    toUsd: last.open_interest_usd,
    changeUsd: last.open_interest_usd - first.open_interest_usd,
    changePct: pct(first.open_interest_usd, last.open_interest_usd),
    priceChangePct: pct(first.mark_px, last.mark_px),
  };
}

const VALUE: Record<OiSortKey, (r: OiChange) => number | string> = {
  coin: (r) => r.coin,
  to: (r) => r.to_usd,
  abs: (r) => Math.abs(r.change_usd),
  pct: (r) => r.change_pct,
  price: (r) => r.price_change_pct,
};

export function sortChanges(rows: readonly OiChange[], key: OiSortKey, dir: SortDir): OiChange[] {
  return sortBy(rows, VALUE[key], dir, (r) => r.coin);
}
