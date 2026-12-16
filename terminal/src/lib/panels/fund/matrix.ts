import type { components } from '../../api/schema';
import { fundingRate, signedPercent } from '../../format';
import type { TimePoint } from '../_derivs/chart';
import { divergingStep } from '../_derivs/scale';
import { sortBy, type SortDir } from '../_derivs/sort';

type FundingRow = components['schemas']['FundingRow'];
export type FundUnit = 'apr' | 'hourly';

export const HL = 'hyperliquid';
export const HOURS_PER_YEAR = 8760;
export const FUNDING_STEPS_APR = [2, 15, 40, 100] as const;
const KNOWN_ORDER = [HL, 'binance', 'bybit', 'okx'];
const SHORT: Record<string, string> = {
  hyperliquid: 'HL',
  binance: 'BIN',
  bybit: 'BYB',
  okx: 'OKX',
};

export interface Spread {
  value: number;
  venue: string;
}

export interface MatrixRow {
  coin: string;
  rates: Readonly<Record<string, number | null>>;
  spread: Spread | null;
}

export function venueShort(venue: string): string {
  return SHORT[venue] ?? venue.slice(0, 4).toUpperCase();
}

export function annualisedPct(hourly: number): number {
  return hourly * HOURS_PER_YEAR * 100;
}

export function inUnit(hourly: number, unit: FundUnit): number {
  return unit === 'apr' ? annualisedPct(hourly) : hourly * 100;
}

export function formatRate(hourly: number | null, unit: FundUnit): string {
  if (hourly === null) return fundingRate(null);
  return unit === 'apr' ? signedPercent(annualisedPct(hourly), 2) : fundingRate(hourly);
}

export function fundingStep(hourly: number | null): number {
  return divergingStep(hourly === null ? null : annualisedPct(hourly), FUNDING_STEPS_APR);
}

export function venuesOf(rows: readonly FundingRow[]): string[] {
  const seen = new Set<string>([HL]);
  for (const row of rows) for (const p of row.predicted) seen.add(p.venue);
  const rank = (v: string) => {
    const i = KNOWN_ORDER.indexOf(v);
    return i === -1 ? KNOWN_ORDER.length : i;
  };
  return [...seen].sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
}

export function spreadOf(rates: Readonly<Record<string, number | null>>): Spread | null {
  const hl = rates[HL];
  if (hl === null || hl === undefined) return null;
  let best: Spread | null = null;
  for (const [venue, rate] of Object.entries(rates)) {
    if (venue === HL || rate === null) continue;
    const value = hl - rate;
    if (best === null || Math.abs(value) > Math.abs(best.value)) best = { value, venue };
  }
  return best;
}

export function buildMatrix(rows: readonly FundingRow[]): MatrixRow[] {
  return rows.map((row) => {
    const rates: Record<string, number | null> = {};
    for (const p of row.predicted) rates[p.venue] = p.rate_hourly;
    rates[HL] = row.funding_hourly ?? rates[HL] ?? null;
    return { coin: row.coin, rates, spread: spreadOf(rates) };
  });
}

export function inMarket(coin: string, market: 'crypto' | 'hip3' | 'all'): boolean {
  if (market === 'all') return true;
  return coin.includes(':') === (market === 'hip3');
}

export function sortValue(row: MatrixRow, key: string): number | string | null {
  if (key === 'coin') return row.coin;
  if (key === 'abs') {
    const hl = row.rates[HL];
    return hl === null || hl === undefined ? null : Math.abs(hl);
  }
  if (key === 'spread') return row.spread === null ? null : Math.abs(row.spread.value);
  return row.rates[key.slice(2)] ?? null;
}

export function sortMatrix(rows: readonly MatrixRow[], key: string, dir: SortDir): MatrixRow[] {
  return sortBy(
    rows,
    (r) => sortValue(r, key),
    dir,
    (r) => r.coin,
  );
}

export function parseHistory(raw: unknown): TimePoint[] {
  if (!Array.isArray(raw)) return [];
  const out: TimePoint[] = [];
  for (const item of raw) {
    if (typeof item !== 'object' || item === null) continue;
    const { time, fundingRate: rate } = item as Record<string, unknown>;
    const value = typeof rate === 'string' ? Number(rate) : rate;
    if (typeof time === 'number' && typeof value === 'number' && Number.isFinite(value)) {
      out.push({ time, value });
    }
  }
  return out;
}

export function historyRange(days: number, now: number): { start_time: number; end_time: number } {
  const hour = 3_600_000;
  const end = Math.ceil(now / hour) * hour;
  return { start_time: end - days * 24 * hour, end_time: end };
}
