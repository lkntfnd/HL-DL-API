import type { SeriesMarkerBar, UTCTimestamp } from 'lightweight-charts';
import { signedUsd, usd } from '../../format';

export type ChartEvent =
  | { kind: 'liq'; side: 'long' | 'short'; notional: number; time: number }
  | { kind: 'whale'; side: 'buy' | 'sell'; notional: number; time: number };

type MarkerKey = 'liq-long' | 'liq-short' | 'whale-buy' | 'whale-sell';
type Tone = 'up' | 'down' | 'amber';

// Long liquidations are forced sells, short liquidations forced buys: shape and letter say which.
const STYLE: Record<
  MarkerKey,
  Pick<SeriesMarkerBar<UTCTimestamp>, 'position' | 'shape'> & {
    tone: Tone;
    text: (n: number) => string;
  }
> = {
  'liq-long': {
    position: 'aboveBar',
    shape: 'arrowDown',
    tone: 'down',
    text: (n) => `L ${usd(n)}`,
  },
  'liq-short': { position: 'belowBar', shape: 'arrowUp', tone: 'up', text: (n) => `S ${usd(n)}` },
  'whale-buy': { position: 'belowBar', shape: 'circle', tone: 'amber', text: (n) => signedUsd(n) },
  'whale-sell': {
    position: 'aboveBar',
    shape: 'square',
    tone: 'amber',
    text: (n) => signedUsd(-n),
  },
};

const SIZE_FLOOR_USD = 10_000;
const SIZE_CEIL_USD = 10_000_000;

export function markerSize(notional: number): number {
  const span = Math.log10(SIZE_CEIL_USD / SIZE_FLOOR_USD);
  const f = Math.min(1, Math.max(0, Math.log10(Math.max(notional, 1) / SIZE_FLOOR_USD) / span));
  return Math.round((0.5 + 2 * f) * 10) / 10;
}

export function buildMarkers(
  events: Iterable<ChartEvent>,
  intervalMs: number,
  range: { first: number; last: number } | null,
  colors: Record<Tone, string>,
): SeriesMarkerBar<UTCTimestamp>[] {
  if (range === null) return [];
  const groups = new Map<string, { time: number; key: MarkerKey; notional: number }>();
  for (const e of events) {
    const time = (Math.floor(e.time / intervalMs) * intervalMs) / 1000;
    if (time < range.first || time > range.last) continue;
    const key = `${e.kind}-${e.side}` as MarkerKey;
    const id = `${time}|${key}`;
    const group = groups.get(id);
    if (group) group.notional += e.notional;
    else groups.set(id, { time, key, notional: e.notional });
  }
  return [...groups.entries()]
    .sort(([, a], [, b]) => a.time - b.time || a.key.localeCompare(b.key))
    .map(([id, g]) => {
      const style = STYLE[g.key];
      return {
        id,
        time: g.time as UTCTimestamp,
        position: style.position,
        shape: style.shape,
        color: colors[style.tone],
        text: style.text(g.notional),
        size: markerSize(g.notional),
      };
    });
}
