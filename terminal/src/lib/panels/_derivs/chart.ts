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

export interface PaneSummary {
  from: number;
  to: number;
  min: number;
  max: number;
  first: number;
  last: number;
}

export function summarize(points: readonly TimePoint[]): PaneSummary | null {
  const series = toSeries(points);
  const head = series[0];
  const tail = series[series.length - 1];
  if (!head || !tail) return null;
  let min = head.value;
  let max = head.value;
  for (const p of series) {
    if (p.value < min) min = p.value;
    if (p.value > max) max = p.value;
  }
  return {
    from: head.time * 1000,
    to: tail.time * 1000,
    min,
    max,
    first: head.value,
    last: tail.value,
  };
}
