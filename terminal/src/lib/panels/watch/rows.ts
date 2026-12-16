import type { components } from '../../api/schema';
import type { WatchSettings, WatchSortKey } from './def';

type PriceRow = components['schemas']['PriceRow'];
type UniverseRow = components['schemas']['UniverseRow'];

export interface QuoteRow {
  coin: string;
  mid: number | null;
  change: number | null;
  funding: number | null;
  oiUsd: number | null;
  volumeUsd: number | null;
}

export function liveChange(mid: number | null, universe: UniverseRow | undefined): number | null {
  if (!universe || universe.change_24h_pct === null) return null;
  const mark = universe.mark;
  if (mid === null || mark === null || mark <= 0) return universe.change_24h_pct;
  const dayAgo = mark / (1 + universe.change_24h_pct / 100);
  return (mid / dayAgo - 1) * 100;
}

export function buildRows(
  prices: Readonly<Record<string, PriceRow>>,
  universe: Readonly<Record<string, UniverseRow>>,
  liveMids: Readonly<Record<string, number>>,
  market: WatchSettings['market'],
): QuoteRow[] {
  const rows: QuoteRow[] = [];
  for (const [coin, p] of Object.entries(prices)) {
    const hip3 = coin.includes(':');
    if ((market === 'crypto' && hip3) || (market === 'hip3' && !hip3)) continue;
    const mid = liveMids[coin] ?? p.mid;
    rows.push({
      coin,
      mid,
      change: liveChange(mid, universe[coin]),
      funding: p.funding,
      oiUsd: p.open_interest_usd,
      volumeUsd: p.volume_24h_usd,
    });
  }
  return rows;
}

const FIELD: Record<Exclude<WatchSortKey, 'coin'>, keyof QuoteRow> = {
  mid: 'mid',
  change: 'change',
  funding: 'funding',
  oi: 'oiUsd',
  volume: 'volumeUsd',
};

export function sortRows(
  rows: QuoteRow[],
  key: WatchSortKey,
  dir: WatchSettings['sortDir'],
): QuoteRow[] {
  const sign = dir === 'asc' ? 1 : -1;
  if (key === 'coin') return [...rows].sort((a, b) => sign * a.coin.localeCompare(b.coin));
  const field = FIELD[key];
  return [...rows].sort((a, b) => {
    const x = a[field] as number | null;
    const y = b[field] as number | null;
    if (x === null || y === null)
      return x === y ? a.coin.localeCompare(b.coin) : x === null ? 1 : -1;
    return sign * (x - y) || a.coin.localeCompare(b.coin);
  });
}
