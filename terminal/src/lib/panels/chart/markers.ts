import type { SeriesMarkerBar, UTCTimestamp } from 'lightweight-charts';
import { signedUsd, usd } from '../../format';

export type ChartEvent =
  | { kind: 'liq'; side: 'long' | 'short'; notional: number; time: number }
  | { kind: 'whale'; side: 'buy' | 'sell'; notional: number; time: number };

export type MarkerKey = 'liq-long' | 'liq-short' | 'whale-buy' | 'whale-sell';
type Tone = 'up' | 'down' | 'amber';
type Position = 'aboveBar' | 'belowBar';

// Long liquidations are forced sells, short liquidations forced buys: shape and letter say which.
const STYLE: Record<
  MarkerKey,
  { position: Position; shape: SeriesMarkerBar<UTCTimestamp>['shape']; tone: Tone }
> = {
  'liq-long': { position: 'aboveBar', shape: 'arrowDown', tone: 'down' },
  'liq-short': { position: 'belowBar', shape: 'arrowUp', tone: 'up' },
  'whale-buy': { position: 'belowBar', shape: 'circle', tone: 'amber' },
  'whale-sell': { position: 'aboveBar', shape: 'square', tone: 'amber' },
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

export interface LabelRule {
  minUsd: number;
  gapBars: number;
}

export interface MarkerPlan {
  markers: SeriesMarkerBar<UTCTimestamp>[];
  totals: Map<number, BarTotals>;
}

interface Slot {
  time: number;
  position: Position;
  lead: MarkerKey;
  total: number;
}

// One marker per bar and side of the bar. Text goes on the largest prints first, at least
// `gapBars` apart and never on the newest `gapBars` bars; everything else is in the readout.
export function buildMarkers(
  events: Iterable<ChartEvent>,
  intervalMs: number,
  range: { first: number; last: number } | null,
  colors: Record<Tone, string>,
  label: LabelRule,
): MarkerPlan {
  const totals = new Map<number, BarTotals>();
  if (range === null) return { markers: [], totals };
  for (const e of events) {
    const time = (Math.floor(e.time / intervalMs) * intervalMs) / 1000;
    if (time < range.first || time > range.last) continue;
    let bar = totals.get(time);
    if (!bar) {
      bar = { 'liq-long': 0, 'liq-short': 0, 'whale-buy': 0, 'whale-sell': 0 };
      totals.set(time, bar);
    }
    bar[`${e.kind}-${e.side}` as MarkerKey] += e.notional;
  }

  const slots: Slot[] = [];
  for (const [time, bar] of [...totals].sort(([a], [b]) => a - b)) {
    for (const position of ['aboveBar', 'belowBar'] as const) {
      const keys = KEYS.filter((k) => STYLE[k].position === position && bar[k] > 0);
      if (keys.length === 0) continue;
      const lead = keys.reduce((a, b) => (bar[b] > bar[a] ? b : a));
      slots.push({ time, position, lead, total: keys.reduce((sum, k) => sum + bar[k], 0) });
    }
  }

  const barS = intervalMs / 1000;
  const gap = Math.max(1, label.gapBars);
  const labelled = new Set<Slot>();
  const taken: Record<Position, number[]> = { aboveBar: [], belowBar: [] };
  const candidates = slots
    .filter((s) => s.total >= label.minUsd && (range.last - s.time) / barS >= gap)
    .sort((a, b) => b.total - a.total || a.time - b.time);
  for (const s of candidates) {
    if (taken[s.position].every((t) => Math.abs(t - s.time) / barS >= gap)) {
      labelled.add(s);
      taken[s.position].push(s.time);
    }
  }

  const markers = slots.map((s) => {
    const style = STYLE[s.lead];
    const bar = totals.get(s.time)!;
    return {
      id: `${s.time}|${s.position}`,
      time: s.time as UTCTimestamp,
      position: s.position,
      shape: style.shape,
      color: colors[style.tone],
      text: labelled.has(s) ? markerText(s.lead, bar[s.lead]) : '',
      size: markerSize(s.total),
    };
  });
  return { markers, totals };
}
