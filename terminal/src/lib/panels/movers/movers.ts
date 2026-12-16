import type { components } from '../../api/schema';
import { fundingRate, signedPercent, usd } from '../../format';
import { sortBy, type SortDir } from '../_derivs/sort';
import type { MoverBy, MoverSortKey, MoverWindow } from './def';

type MoverRow = components['schemas']['MoverRow'];

export interface RankedMover extends MoverRow {
  rank: number;
}

export interface Measure {
  label: string;
  header: string;
  groups: readonly [string, string];
  signed: boolean;
  format: (value: number) => string;
}

export const MEASURES: Record<MoverBy, Measure> = {
  change: {
    label: 'CHG',
    header: 'CHG %',
    groups: ['GAINERS', 'LOSERS'],
    signed: true,
    format: (v) => signedPercent(v),
  },
  volume: {
    label: 'VOL',
    header: 'VOL USD',
    groups: ['HIGHEST VOLUME', 'LOWEST VOLUME'],
    signed: false,
    format: usd,
  },
  oi_change: {
    label: 'OI',
    header: 'OI Δ %',
    groups: ['OI RISING', 'OI FALLING'],
    signed: true,
    format: (v) => signedPercent(v),
  },
  funding: {
    label: 'FUND',
    header: 'FUND 1H%',
    groups: ['LONGS PAY', 'SHORTS PAY'],
    signed: true,
    format: fundingRate,
  },
};

export function usesWindow(by: MoverBy): boolean {
  return by !== 'funding';
}

export function needsUptime(by: MoverBy, window: MoverWindow): boolean {
  return usesWindow(by) && window !== '24h';
}

export function ranked(rows: readonly MoverRow[]): RankedMover[] {
  return rows.map((row, i) => ({ ...row, rank: i + 1 }));
}

export function sortMovers(
  rows: readonly RankedMover[],
  key: MoverSortKey,
  dir: SortDir,
): RankedMover[] {
  const value = (r: RankedMover) => (key === 'coin' ? r.coin : key === 'mark' ? r.mark : r.rank);
  return sortBy(rows, value, dir, (r) => r.coin);
}

export function maxAbs(...groups: readonly (readonly MoverRow[])[]): number {
  let max = 0;
  for (const rows of groups) for (const r of rows) max = Math.max(max, Math.abs(r.value));
  return max;
}
