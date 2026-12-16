import type { components } from '../../api/schema';

type LiqLevel = components['schemas']['LiqLevel'];

export const BAND_STEP_PCT = 0.05;
export const MAX_DRAWN_BANDS = 1000;

export interface LevelsQuery {
  band_pct: number;
  range_pct: number;
}

export interface Band {
  low: number;
  high: number;
  longUsd: number;
  shortUsd: number;
  positions: number;
  side: 'below' | 'above';
  // Long USD liquidated on the way down from the mark to this band, or short USD on the way up.
  cum: number;
}

export interface Ladder {
  mark: number;
  bandPct: number;
  rangePct: number;
  bands: Band[];
  maxCum: number;
  maxBandUsd: number;
}

const steps = (pct: number) => Math.round(pct / BAND_STEP_PCT);
const fromSteps = (n: number) => Number((n * BAND_STEP_PCT).toFixed(2));

// Rounds like the server does, so the cache key and the drawn bands match the response.
export function levelsQuery(bandPct: number, rangePct: number): LevelsQuery {
  const range = Math.min(50, Math.max(1, Math.round(Number.isFinite(rangePct) ? rangePct : 20)));
  const wanted = Math.min(100, Math.max(1, steps(Number.isFinite(bandPct) ? bandPct : 0.5)));
  const minSteps = Math.ceil((2 * range) / MAX_DRAWN_BANDS / BAND_STEP_PCT - 1e-9);
  const maxSteps = steps(range);
  return {
    band_pct: fromSteps(Math.min(maxSteps, Math.max(minSteps, wanted))),
    range_pct: range,
  };
}

export function buildLadder(
  mark: number,
  bandPct: number,
  rangePct: number,
  levels: readonly LiqLevel[],
): Ladder {
  const width = (mark * bandPct) / 100;
  const low = Math.max(0, mark - (mark * rangePct) / 100);
  const high = mark + (mark * rangePct) / 100;
  if (!(width > 0) || !(high > low)) {
    return { mark, bandPct, rangePct, bands: [], maxCum: 0, maxBandUsd: 0 };
  }
  const byIndex = new Map<number, LiqLevel>();
  for (const level of levels) byIndex.set(Math.round((level.price_low - low) / width), level);
  const count = Math.max(
    Math.ceil((high - low) / width - 1e-9),
    ...[...byIndex.keys()].map((i) => i + 1),
  );

  const bands: Band[] = [];
  for (let i = 0; i < count; i++) {
    const level = byIndex.get(i);
    const bandLow = low + i * width;
    bands.push({
      low: bandLow,
      high: bandLow + width,
      longUsd: level?.long_usd ?? 0,
      shortUsd: level?.short_usd ?? 0,
      positions: level?.positions ?? 0,
      side: bandLow + width / 2 < mark ? 'below' : 'above',
      cum: 0,
    });
  }

  let longs = 0;
  for (let i = bands.length - 1; i >= 0; i--) {
    const band = bands[i]!;
    if (band.side === 'below') band.cum = longs += band.longUsd;
  }
  let shorts = 0;
  let maxBandUsd = 0;
  for (const band of bands) {
    maxBandUsd = Math.max(maxBandUsd, band.longUsd + band.shortUsd);
    if (band.side === 'above') band.cum = shorts += band.shortUsd;
  }
  return { mark, bandPct, rangePct, bands, maxCum: Math.max(longs, shorts), maxBandUsd };
}
