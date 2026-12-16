import type { UTCTimestamp } from 'lightweight-charts';

type LiqFile = '12h.json' | '2d.json' | '7d.json';

export const INTERVALS = {
  '1m': { ms: 60_000, candles: 720, liqFile: '12h.json' },
  '5m': { ms: 300_000, candles: 576, liqFile: '2d.json' },
  '15m': { ms: 900_000, candles: 672, liqFile: '7d.json' },
  '1h': { ms: 3_600_000, candles: 720, liqFile: '7d.json' },
  '4h': { ms: 14_400_000, candles: 540, liqFile: '7d.json' },
  '1d': { ms: 86_400_000, candles: 365, liqFile: '7d.json' },
} as const satisfies Record<string, { ms: number; candles: number; liqFile: LiqFile }>;

export type Interval = keyof typeof INTERVALS;

export const INTERVAL_OPTIONS = (Object.keys(INTERVALS) as Interval[]).map((value) => ({
  value,
  label: value,
}));

export interface Candle {
  time: UTCTimestamp;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
}

// Candles cost upstream weight per request; the live tail comes from the mids stream between polls.
export function pollMs(interval: Interval): number {
  return Math.min(300_000, Math.max(60_000, INTERVALS[interval].ms));
}

export function candleStart(interval: Interval, now: number): number {
  const { ms, candles } = INTERVALS[interval];
  return Math.floor(now / ms) * ms - candles * ms;
}

function num(value: unknown): number {
  return typeof value === 'string' || typeof value === 'number' ? Number(value) : Number.NaN;
}

export function parseCandles(raw: unknown): Candle[] {
  if (!Array.isArray(raw)) throw new Error('candles: expected an array');
  const byTime = new Map<number, Candle>();
  for (const row of raw as unknown[]) {
    if (typeof row !== 'object' || row === null) continue;
    const r = row as Record<string, unknown>;
    const candle = {
      time: Math.floor(num(r['t']) / 1000) as UTCTimestamp,
      open: num(r['o']),
      high: num(r['h']),
      low: num(r['l']),
      close: num(r['c']),
      volume: num(r['v']),
    };
    if (Object.values(candle).every(Number.isFinite)) byTime.set(candle.time, candle);
  }
  return [...byTime.values()].sort((a, b) => a.time - b.time);
}

export function applyMid(
  last: Candle | undefined,
  mid: number,
  now: number,
  intervalMs: number,
): Candle | null {
  if (!last || !(mid > 0)) return null;
  const bucket = ((Math.floor(now / intervalMs) * intervalMs) / 1000) as UTCTimestamp;
  if (bucket < last.time) return null;
  if (bucket === last.time) {
    return {
      ...last,
      close: mid,
      high: Math.max(last.high, mid),
      low: Math.min(last.low, mid),
    };
  }
  return {
    time: bucket,
    open: last.close,
    high: Math.max(last.close, mid),
    low: Math.min(last.close, mid),
    close: mid,
    volume: 0,
  };
}

export function changePct(candle: Candle): number {
  return candle.open === 0 ? 0 : (candle.close / candle.open - 1) * 100;
}
