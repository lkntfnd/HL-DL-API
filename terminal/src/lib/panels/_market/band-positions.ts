import type { components } from '../../api/schema';

export type LabeledPosition = components['schemas']['LabeledPosition'];

export interface PriceRange {
  low: number;
  high: number;
}

/** Tracked positions of `coin` whose liquidation price is in [low, high), largest notional first. */
export function positionsInBand(
  positions: Iterable<LabeledPosition>,
  coin: string,
  band: PriceRange,
): LabeledPosition[] {
  const seen = new Set<string>();
  const out: LabeledPosition[] = [];
  for (const p of positions) {
    const liq = p.liquidation_px;
    if (p.coin !== coin || liq === undefined || liq < band.low || liq >= band.high) continue;
    const key = `${p.address.toLowerCase()}|${p.side}`;
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(p);
  }
  return out.sort((a, b) => b.notional - a.notional || a.address.localeCompare(b.address));
}
