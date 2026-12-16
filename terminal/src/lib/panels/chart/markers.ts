import type { SeriesMarkerPrice, UTCTimestamp } from 'lightweight-charts';
import { signedUsd, usd } from '../../format';

export type ChartEvent =
  | { kind: 'liq'; side: 'long' | 'short'; notional: number; time: number }
  | { kind: 'whale'; side: 'buy' | 'sell'; notional: number; time: number };

export type MarkerKey = 'liq-long' | 'liq-short' | 'whale-buy' | 'whale-sell';
type Tone = 'up' | 'down' | 'amber';
type Position = 'atPriceTop' | 'atPriceBottom';

// Long liquidations are forced sells, short liquidations forced buys: shape and letter say which.
const STYLE: Record<
  MarkerKey,
  { position: Position; shape: SeriesMarkerPrice<UTCTimestamp>['shape']; tone: Tone }
> = {
  'liq-long': { position: 'atPriceTop', shape: 'arrowDown', tone: 'down' },
  'liq-short': { position: 'atPriceBottom', shape: 'arrowUp', tone: 'up' },
  'whale-buy': { position: 'atPriceBottom', shape: 'circle', tone: 'amber' },
  'whale-sell': { position: 'atPriceTop', shape: 'square', tone: 'amber' },
};

const KEYS: readonly MarkerKey[] = ['liq-long', 'liq-short', 'whale-buy', 'whale-sell'];

export function markerText(key: MarkerKey, notional: number): string {
  switch (key) {
    case 'liq-long':
      return `L ${usd(notional)}`;
    case 'liq-short':
      return `S ${usd(notional)}`;
    case 'whale-buy':
      return signedUsd(notional);
    case 'whale-sell':
      return signedUsd(-notional);
  }
}

const SIZE_FLOOR_USD = 10_000;
const SIZE_CEIL_USD = 10_000_000;
const SIZE_MIN = 0.6;
const SIZE_MAX = 1.5;

export function markerSize(notional: number): number {
  const span = Math.log10(SIZE_CEIL_USD / SIZE_FLOOR_USD);
  const f = Math.min(1, Math.max(0, Math.log10(Math.max(notional, 1) / SIZE_FLOOR_USD) / span));
  return Math.round((SIZE_MIN + (SIZE_MAX - SIZE_MIN) * f) * 10) / 10;
}

export type BarTotals = Record<MarkerKey, number>;

export interface Bar {
  time: number;
  high: number;
  low: number;
}

export interface MarkerLayout {
  /** Pixels between neighbouring bars. */
  spacing: number;
  labelMinUsd: number;
  labelPx: number;
}

export interface MarkerPlan {
  markers: SeriesMarkerPrice<UTCTimestamp>[];
  totals: Map<number, BarTotals>;
}

interface Slot {
  time: number;
  position: Position;
  lead: MarkerKey;
  total: number;
  width: number;
}

const MARKER_GAP_PX = 2;

/** Width in px lightweight-charts gives a marker of `size` at this bar spacing, rounded up. */
export function markerPx(spacing: number, size: number): number {
  return Math.ceil(Math.min(Math.max(spacing, 12), 30) * size) + 2;
}

// One marker per bar and side. Markers on a side never overlap: the largest print in a crowd keeps
// its marker and the rest stay in the readout. Each marker sits above the highest high (or below the
// lowest low) of every bar it or its label spans, so no candle, the newest included, is covered.
// Text goes on the largest prints first, `labelPx` apart and never on the newest bars it would span.
export function buildMarkers(
  events: Iterable<ChartEvent>,
  intervalMs: number,
  bars: readonly Bar[],
  colors: Record<Tone, string>,
  layout: MarkerLayout,
): MarkerPlan {
  const totals = new Map<number, BarTotals>();
  const first = bars[0];
  const last = bars[bars.length - 1];
  if (!first || !last) return { markers: [], totals };
  for (const e of events) {
    const time = (Math.floor(e.time / intervalMs) * intervalMs) / 1000;
    if (time < first.time || time > last.time) continue;
    let bar = totals.get(time);
    if (!bar) {
      bar = { 'liq-long': 0, 'liq-short': 0, 'whale-buy': 0, 'whale-sell': 0 };
      totals.set(time, bar);
    }
    bar[`${e.kind}-${e.side}` as MarkerKey] += e.notional;
  }

  const spacing = Math.max(1, layout.spacing);
  const barS = intervalMs / 1000;
  const px = (a: number, b: number) => (Math.abs(a - b) / barS) * spacing;

  const slots: Slot[] = [];
  for (const [time, bar] of [...totals].sort(([a], [b]) => a - b)) {
    for (const position of ['atPriceTop', 'atPriceBottom'] as const) {
      const keys = KEYS.filter((k) => STYLE[k].position === position && bar[k] > 0);
      if (keys.length === 0) continue;
      const lead = keys.reduce((a, b) => (bar[b] > bar[a] ? b : a));
      const total = keys.reduce((sum, k) => sum + bar[k], 0);
      slots.push({ time, position, lead, total, width: markerPx(spacing, markerSize(total)) });
    }
  }

  const bySize = [...slots].sort((a, b) => b.total - a.total || a.time - b.time);
  const kept = new Set<Slot>();
  for (const s of bySize) {
    const clear = [...kept].every(
      (k) =>
        k.position !== s.position || px(k.time, s.time) >= (k.width + s.width) / 2 + MARKER_GAP_PX,
    );
    if (clear) kept.add(s);
  }

  const labelled = new Set<Slot>();
  for (const s of bySize) {
    if (!kept.has(s) || s.total < layout.labelMinUsd || px(last.time, s.time) < layout.labelPx) {
      continue;
    }
    const apart = [...labelled].every(
      (l) => l.position !== s.position || px(l.time, s.time) >= layout.labelPx,
    );
    if (apart) labelled.add(s);
  }

  const markers: SeriesMarkerPrice<UTCTimestamp>[] = [];
  for (const s of slots) {
    if (!kept.has(s)) continue;
    const reach = Math.max(s.width, labelled.has(s) ? layout.labelPx : 0) / 2;
    const near = bars.filter((b) => px(b.time, s.time) <= reach);
    if (near.length === 0) continue;
    const style = STYLE[s.lead];
    const bar = totals.get(s.time)!;
    markers.push({
      id: `${s.time}|${s.position}`,
      time: s.time as UTCTimestamp,
      position: s.position,
      price:
        s.position === 'atPriceTop'
          ? Math.max(...near.map((b) => b.high))
          : Math.min(...near.map((b) => b.low)),
      shape: style.shape,
      color: colors[style.tone],
      text: labelled.has(s) ? markerText(s.lead, bar[s.lead]) : '',
      size: markerSize(s.total),
    });
  }
  return { markers, totals };
}
