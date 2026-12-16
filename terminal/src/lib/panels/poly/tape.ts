import type { components } from '../../api/schema';
import { MISSING } from '../../format';

export type PolyTrade = components['schemas']['PolyTrade'];

export interface FillRow {
  key: string;
  trade: PolyTrade;
  live: boolean;
  arrivedAt: number;
}

export const TAPE_CAPACITY = 1000;
export const HEAT_FLOOR_USD = 1_000;
export const HEAT_CEIL_USD = 1_000_000;
export const HEAT_STEPS = 6;

export function fillKey(t: PolyTrade): string {
  return `${t.tx}|${t.wallet}|${t.time}|${t.side}|${t.outcome}|${t.price}|${t.size}`;
}

export function mergeFills(
  current: readonly FillRow[],
  incoming: readonly PolyTrade[],
  live: boolean,
  now: number,
  capacity = TAPE_CAPACITY,
): { rows: FillRow[]; added: FillRow[] } {
  const seen = new Set(current.map((r) => r.key));
  const added: FillRow[] = [];
  for (const trade of incoming) {
    const key = fillKey(trade);
    if (seen.has(key)) continue;
    seen.add(key);
    added.push({ key, trade, live, arrivedAt: now });
  }
  if (added.length === 0) return { rows: current as FillRow[], added };
  const rows = [...added, ...current].sort((a, b) => b.trade.time - a.trade.time);
  return { rows: rows.slice(0, capacity), added };
}

export interface FillFilter {
  minUsd: number;
  query: string;
}

export function filterFills(
  rows: readonly FillRow[],
  filter: FillFilter,
  limit: number,
): FillRow[] {
  const needle = filter.query.trim().toLowerCase();
  const out: FillRow[] = [];
  for (const row of rows) {
    const t = row.trade;
    if (t.usd < filter.minUsd) continue;
    if (
      needle !== '' &&
      !`${t.market}\n${t.outcome}\n${t.name ?? ''}`.toLowerCase().includes(needle)
    ) {
      continue;
    }
    out.push(row);
    if (out.length === limit) break;
  }
  return out;
}

function validPrice(price: number): boolean {
  return Number.isFinite(price) && price >= 0 && price <= 1;
}

export function cents(price: number): string {
  if (!validPrice(price)) return MISSING;
  const c = price * 100;
  return c.toFixed(c > 0 && c < 10 ? 2 : 1);
}

export function impliedPercent(price: number): string {
  return cents(price);
}

export function shortWallet(wallet: string): string {
  return wallet.length > 12 ? `${wallet.slice(0, 6)}…${wallet.slice(-4)}` : wallet;
}

export function traderLabel(t: { name?: string; wallet: string }): string {
  const name = t.name?.trim();
  return name ? name : shortWallet(t.wallet);
}

export function heatFraction(usd: number): number {
  if (!(usd > HEAT_FLOOR_USD)) return 0;
  const span = Math.log10(HEAT_CEIL_USD) - Math.log10(HEAT_FLOOR_USD);
  return Math.min(1, (Math.log10(usd) - Math.log10(HEAT_FLOOR_USD)) / span);
}

export function heatStep(usd: number): number {
  return Math.max(1, Math.ceil(heatFraction(usd) * HEAT_STEPS));
}
