import type { components } from '../../api/schema';
import { sortBy, type SortDir } from '../_derivs/sort';
import type { HlpSortKey } from './def';

type HlpNet = components['schemas']['HlpNet'];
type HlpFlip = components['schemas']['HlpFlip'];
type Signal = components['schemas']['HlpSentiment']['signal'];

export const HLP_HOURS = [1, 6, 12, 24, 72, 168] as const;
export const Z_RANGE = 3;
export const MIN_SAMPLES = 30;

export function roundHours(hours: number): (typeof HLP_HOURS)[number] {
  return HLP_HOURS.find((h) => h >= hours) ?? 168;
}

export function sideWord(usd: number): 'LONG' | 'SHORT' | 'FLAT' {
  return usd > 0 ? 'LONG' : usd < 0 ? 'SHORT' : 'FLAT';
}

export function zPosition(z: number, range = Z_RANGE): { fraction: number; clipped: boolean } {
  const clamped = Math.min(range, Math.max(-range, z));
  return { fraction: (clamped + range) / (2 * range), clipped: clamped !== z };
}

export const SIGNAL_LABEL: Record<Signal, string> = {
  retail_heavily_long: 'RETAIL HEAVILY LONG',
  retail_long: 'RETAIL LONG',
  neutral: 'NEUTRAL',
  retail_short: 'RETAIL SHORT',
  retail_heavily_short: 'RETAIL HEAVILY SHORT',
};

export function mergeFlips(
  live: readonly HlpFlip[],
  fetched: readonly HlpFlip[],
  limit: number,
): HlpFlip[] {
  const byTime = new Map<number, HlpFlip>();
  for (const flip of [...fetched, ...live]) byTime.set(flip.time, flip);
  return [...byTime.values()].sort((a, b) => b.time - a.time).slice(0, limit);
}

const VALUE: Record<HlpSortKey, (r: HlpNet) => number | string> = {
  coin: (r) => r.coin,
  abs: (r) => Math.abs(r.notional_usd),
  notional: (r) => r.notional_usd,
  size: (r) => r.size,
};

export function sortNets(rows: readonly HlpNet[], key: HlpSortKey, dir: SortDir): HlpNet[] {
  return sortBy(rows, VALUE[key], dir, (r) => r.coin);
}
