import type { operations } from '../../api/schema';

export type ProfileWindow = NonNullable<
  NonNullable<operations['getVolumeProfile']['parameters']['query']>['window']
>;
export const PROFILE_WINDOWS: readonly ProfileWindow[] = ['15m', '1h', '4h', '24h'];
export const PROFILE_WINDOW_MS: Readonly<Record<ProfileWindow, number>> = {
  '15m': 15 * 60_000,
  '1h': 60 * 60_000,
  '4h': 4 * 60 * 60_000,
  '24h': 24 * 60 * 60_000,
};

export interface ProfileRow {
  /** Bucket low edge. */
  price: number;
  buyUsd: number;
  sellUsd: number;
}

export interface Profile {
  coin: string;
  window: string;
  mark: number | null;
  bucketSize: number;
  rows: ProfileRow[];
  /** Time in ms of the oldest trade the server holds for the window, null when it holds none. */
  coveredFrom: number | null;
}

export interface ProfileStats {
  total: number;
  maxRow: number;
  /** Index of the point of control, -1 when there is no volume. */
  poc: number;
  /** Inclusive row indexes of the value area, -1 when there is no volume. */
  vaLow: number;
  vaHigh: number;
}

export const VALUE_AREA_SHARE = 0.7;

const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);

export function parseProfile(raw: unknown): Profile {
  if (typeof raw !== 'object' || raw === null) throw new Error('expected an object');
  const r = raw as Record<string, unknown>;
  const bucketSize = num(r['bucket_size']);
  if (!Array.isArray(r['rows']) || bucketSize === null || bucketSize <= 0) {
    throw new Error('expected rows and a positive bucket_size');
  }
  const rows: ProfileRow[] = [];
  for (const item of r['rows'] as unknown[]) {
    if (typeof item !== 'object' || item === null) continue;
    const o = item as Record<string, unknown>;
    const price = num(o['price']);
    const buyUsd = num(o['buy_usd']);
    const sellUsd = num(o['sell_usd']);
    if (price === null || buyUsd === null || sellUsd === null) continue;
    rows.push({ price, buyUsd: Math.max(0, buyUsd), sellUsd: Math.max(0, sellUsd) });
  }
  rows.sort((a, b) => a.price - b.price);
  return {
    coin: typeof r['coin'] === 'string' ? r['coin'] : '',
    window: typeof r['window'] === 'string' ? r['window'] : '',
    mark: num(r['mark']),
    bucketSize,
    rows,
    coveredFrom: num(r['covered_from']),
  };
}

/** Minutes of the window the server's data covers, or null when it covers the whole window. */
export function coveredMinutes(profile: Profile, windowMs: number, now: number): number | null {
  if (profile.coveredFrom === null) return null;
  const covered = now - profile.coveredFrom;
  // A minute of slack: the oldest trade in a full window sits just after its start.
  if (covered >= windowMs - 60_000) return null;
  return Math.max(0, Math.floor(covered / 60_000));
}

/** Merges each run of `factor` buckets into one, on a grid anchored at the lowest bucket. */
export function rebin(profile: Profile, factor: number): Profile {
  const k = Math.max(1, Math.floor(factor));
  const first = profile.rows[0];
  if (k === 1 || !first) return profile;
  const size = profile.bucketSize * k;
  const merged = new Map<number, ProfileRow>();
  for (const row of profile.rows) {
    const group = Math.floor(Math.round((row.price - first.price) / profile.bucketSize) / k);
    const into = merged.get(group);
    if (into) {
      into.buyUsd += row.buyUsd;
      into.sellUsd += row.sellUsd;
    } else {
      merged.set(group, {
        price: first.price + group * size,
        buyUsd: row.buyUsd,
        sellUsd: row.sellUsd,
      });
    }
  }
  return { ...profile, bucketSize: size, rows: [...merged.values()] };
}

export const rowTotal = (row: ProfileRow) => row.buyUsd + row.sellUsd;

// Value area grows from the point of control toward the heavier neighbour until it holds 70% of the volume.
export function profileStats(
  rows: readonly ProfileRow[],
  share: number = VALUE_AREA_SHARE,
): ProfileStats {
  let total = 0;
  let maxRow = 0;
  let poc = -1;
  rows.forEach((row, i) => {
    const v = rowTotal(row);
    total += v;
    if (v > maxRow) {
      maxRow = v;
      poc = i;
    }
  });
  if (poc < 0) return { total: 0, maxRow: 0, poc: -1, vaLow: -1, vaHigh: -1 };
  const target = total * share;
  let lo = poc;
  let hi = poc;
  let acc = maxRow;
  while (acc < target - 1e-9) {
    const up = hi + 1 < rows.length ? rowTotal(rows[hi + 1]!) : -1;
    const down = lo > 0 ? rowTotal(rows[lo - 1]!) : -1;
    if (up < 0 && down < 0) break;
    if (up >= down) acc += rows[++hi]!.buyUsd + rows[hi]!.sellUsd;
    else acc += rows[--lo]!.buyUsd + rows[lo]!.sellUsd;
  }
  return { total, maxRow, poc, vaLow: lo, vaHigh: hi };
}

export function bucketIndexAt(profile: Profile, price: number): number {
  const { rows, bucketSize } = profile;
  if (!Number.isFinite(price)) return -1;
  let lo = 0;
  let hi = rows.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (rows[mid]!.price <= price) {
      found = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return found >= 0 && price < rows[found]!.price + bucketSize ? found : -1;
}

export interface BucketReadout {
  low: number;
  high: number;
  buyUsd: number;
  sellUsd: number;
  netUsd: number;
  /** Fraction of the window's volume, 0 to 1. */
  share: number;
}

type Fmt = (value: number) => string;

export function describeBucket(b: BucketReadout, format: { price: Fmt; usd: Fmt }): string {
  return `${format.price(b.low)} to ${format.price(b.high)}: bought ${format.usd(b.buyUsd)}, sold ${format.usd(b.sellUsd)}, net ${b.netUsd < 0 ? '-' : '+'}${format.usd(Math.abs(b.netUsd))}, ${(b.share * 100).toFixed(1)}% of the window's volume.`;
}

export function bucketReadout(
  profile: Profile,
  index: number,
  total: number,
): BucketReadout | null {
  const row = profile.rows[index];
  if (!row) return null;
  return {
    low: row.price,
    high: row.price + profile.bucketSize,
    buyUsd: row.buyUsd,
    sellUsd: row.sellUsd,
    netUsd: row.buyUsd - row.sellUsd,
    share: total > 0 ? rowTotal(row) / total : 0,
  };
}
