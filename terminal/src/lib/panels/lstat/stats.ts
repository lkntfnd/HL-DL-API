import type { JsonOf } from '../../api/client';
import type { components } from '../../api/schema';
import type { Venue } from '../liq/def';
import { share } from '../_derivs/scale';
import { LIQ_WINDOWS, type LiqWindow, type VenueMeasure } from './def';

type SideTotals = components['schemas']['SideTotals'];
type Stats = JsonOf<'/api/all_liquidations/stats.json'>;

export const SHARE_STEPS = [0.1, 0.25, 0.45, 0.65] as const;

export type CoinTotals = SideTotals & { coin: string };

export interface WindowRow {
  window: LiqWindow;
  totals: SideTotals;
  venues: Readonly<Record<Venue, SideTotals>>;
  top: readonly CoinTotals[];
}

export function windowRows(stats: Stats): WindowRow[] {
  return LIQ_WINDOWS.map((window) => {
    const w = stats.windows[window];
    return { window, totals: w, venues: w.by_exchange, top: w.top_coins };
  });
}

export function measureOf(t: SideTotals, measure: VenueMeasure): number {
  return measure === 'long' ? t.long_usd : measure === 'short' ? t.short_usd : t.total_usd;
}

export function longShare(t: SideTotals): number | null {
  return share(t.long_usd, t.long_usd + t.short_usd);
}
