import type { JsonOf } from '../../api/client';
import type { components } from '../../api/schema';
import { sortBy, type SortDir } from '../_derivs/sort';
import type { SignalSortKey, SignalWindow } from './def';

type SmartSignal = components['schemas']['SmartSignal'];
type Trader = components['schemas']['LabeledTraderStats'];
type Leaderboard = JsonOf<'/api/smart_money/leaderboard.json'>;

const ENDPOINTS = {
  '10m': '/api/smart_money/signals_10m.json',
  '1h': '/api/smart_money/signals_1h.json',
  '24h': '/api/smart_money/signals_24h.json',
} as const;

export function signalEndpoint<W extends SignalWindow>(window: W): (typeof ENDPOINTS)[W] {
  return ENDPOINTS[window];
}

export const SIGNAL_LABEL: Record<SmartSignal['signal'], string> = {
  accumulating: 'ACCUMULATING',
  distributing: 'DISTRIBUTING',
  mixed: 'MIXED',
};

const SIGNAL_ORDER: Record<SmartSignal['signal'], number> = {
  accumulating: 2,
  mixed: 1,
  distributing: 0,
};

const VALUE: Record<SignalSortKey, (r: SmartSignal) => number | string> = {
  coin: (r) => r.coin,
  signal: (r) => SIGNAL_ORDER[r.signal],
  smartChange: (r) => Math.abs(r.smart_net_change_usd),
  dumbChange: (r) => Math.abs(r.dumb_net_change_usd),
  smartNet: (r) => r.smart_net_usd,
  dumbNet: (r) => r.dumb_net_usd,
};

export function sortSignals(
  rows: readonly SmartSignal[],
  key: SignalSortKey,
  dir: SortDir,
): SmartSignal[] {
  return sortBy(rows, VALUE[key], dir, (r) => r.coin);
}

export function shortAddress(address: string): string {
  return address.length > 12 ? `${address.slice(0, 6)}…${address.slice(-4)}` : address;
}

export function walletName(trader: Pick<Trader, 'address' | 'label' | 'display_name'>): string {
  return trader.label ?? trader.display_name ?? shortAddress(trader.address);
}

export interface RankRow {
  rank: number;
  address: string;
  name: string;
  equity: number;
  pnlMonth: number;
  roiMonthPct: number;
  pnlAll: number;
  netUsd: number | null;
}

export function rankRows(traders: readonly Trader[], leaderboard: Leaderboard | null): RankRow[] {
  const nets = new Map<string, number>();
  for (const row of leaderboard?.data ?? []) {
    if (row.positions.tracked) nets.set(row.address.toLowerCase(), row.positions.net_usd);
  }
  return traders.map((t, i) => ({
    rank: i + 1,
    address: t.address,
    name: walletName(t),
    equity: t.account_value,
    pnlMonth: t.pnl_month,
    roiMonthPct: t.roi_month * 100,
    pnlAll: t.pnl_all_time,
    netUsd: nets.get(t.address.toLowerCase()) ?? null,
  }));
}
