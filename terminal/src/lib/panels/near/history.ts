import type { components } from '../../api/schema';

type Snapshot = components['schemas']['NearLiqSnapshot'];

export interface Point {
  t: number;
  d: number;
}

export interface Series {
  points: Point[];
  segments: Point[][];
  closest: Point | null;
  last: Point | null;
}

export const GAP_MS = 3 * 60_000;

export function buildSeries(
  snapshots: readonly Snapshot[],
  address: string,
  gapMs = GAP_MS,
): Series {
  const target = address.toLowerCase();
  const points = snapshots
    .filter((s) => s.address.toLowerCase() === target && Number.isFinite(s.distance_pct))
    .map((s) => ({ t: s.time, d: s.distance_pct }))
    .sort((a, b) => a.t - b.t);
  const segments: Point[][] = [];
  let closest: Point | null = null;
  for (const p of points) {
    const current = segments.at(-1);
    const prev = current?.at(-1);
    if (current && prev && p.t - prev.t <= gapMs) current.push(p);
    else segments.push([p]);
    if (closest === null || p.d < closest.d) closest = p;
  }
  return { points, segments, closest, last: points.at(-1) ?? null };
}

export function niceCeil(value: number): number {
  if (!(value > 0)) return 1;
  const pow = 10 ** Math.floor(Math.log10(value));
  const step = [1, 2, 2.5, 5, 10].find((m) => m * pow >= value) ?? 10;
  return step * pow;
}

export interface Scale {
  x: (t: number) => number;
  y: (d: number) => number;
}

export function linePath(segment: readonly Point[], scale: Scale): string {
  return segment
    .map((p, i) => `${i === 0 ? 'M' : 'L'}${scale.x(p.t).toFixed(1)},${scale.y(p.d).toFixed(1)}`)
    .join('');
}

export function nearestIndex(points: readonly Point[], t: number): number {
  if (points.length === 0) return -1;
  let lo = 0;
  let hi = points.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (points[mid]!.t < t) lo = mid + 1;
    else hi = mid;
  }
  if (lo > 0 && t - points[lo - 1]!.t <= points[lo]!.t - t) return lo - 1;
  return lo;
}
