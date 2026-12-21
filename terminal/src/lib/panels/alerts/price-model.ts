import type { PriceAlert } from '../../api/price-alerts';
import { distancePct } from '../../state/price-alerts';
import { sortBy, type SortDir } from '../_derivs/sort';

export type PriceSortKey = 'coin' | 'direction' | 'price' | 'distance' | 'state' | 'time';

export const TEXT_KEYS: readonly PriceSortKey[] = ['coin', 'direction', 'state'];

export const timeOf = (a: PriceAlert): number => a.triggered_ms ?? a.created_ms;

/** Distance of the level from the live mid; a triggered alert has none to report. */
export const distanceOf = (a: PriceAlert, mids: Readonly<Record<string, number>>): number | null =>
  a.state === 'armed' ? distancePct(a.price, mids[a.coin]) : null;

export function sortAlerts(
  rows: readonly PriceAlert[],
  key: PriceSortKey,
  dir: SortDir,
  mids: Readonly<Record<string, number>>,
): PriceAlert[] {
  const value = (a: PriceAlert): number | string | null => {
    switch (key) {
      case 'coin':
        return a.coin;
      case 'direction':
        return a.direction;
      case 'price':
        return a.price;
      case 'distance': {
        const d = distanceOf(a, mids);
        return d === null ? null : Math.abs(d);
      }
      case 'state':
        return a.state;
      case 'time':
        return timeOf(a);
    }
  };
  return sortBy(rows, value, dir, (a) => a.id);
}

/** A price typed into the inline editor: digits with an optional decimal part, above zero. */
export function parsePriceInput(text: string): number | null {
  const clean = text.trim().replaceAll(',', '');
  if (!/^(\d+\.?\d*|\.\d+)$/.test(clean)) return null;
  const value = Number(clean);
  return Number.isFinite(value) && value > 0 ? value : null;
}
