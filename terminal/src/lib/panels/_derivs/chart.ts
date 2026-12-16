import type { UTCTimestamp } from 'lightweight-charts';

export interface TimePoint {
  time: number;
  value: number;
}

export function toSeries(points: readonly TimePoint[]): { time: UTCTimestamp; value: number }[] {
  const out: { time: UTCTimestamp; value: number }[] = [];
  const sorted = [...points]
    .filter((p) => Number.isFinite(p.time) && Number.isFinite(p.value))
    .sort((a, b) => a.time - b.time);
  for (const p of sorted) {
    const time = Math.floor(p.time / 1000) as UTCTimestamp;
    const last = out[out.length - 1];
    if (last && last.time === time) last.value = p.value;
    else out.push({ time, value: p.value });
  }
  return out;
}

export interface ChartPane {
  id: string;
  name: string;
  kind: 'baseline' | 'line';
  points: readonly TimePoint[];
  format: (value: number) => string;
  weight?: number;
}
