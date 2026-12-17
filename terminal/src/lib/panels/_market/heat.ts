export const HEAT_STEPS = 6;
export const HEAT_DECADES = 3;

// Bands below this share of the largest one are not painted on the chart, so a full map stays a heat map and not stripes.
export const HEAT_FLOOR_SHARE = 0.025;

export interface HeatScale {
  max: number;
  floor: number;
  step(usd: number): number;
}

// Log scale over the three decades below the largest band, so one huge cluster does not wash out the rest.
export function heatScale(maxUsd: number): HeatScale {
  const max = Number.isFinite(maxUsd) && maxUsd > 0 ? maxUsd : 0;
  const top = max > 0 ? Math.log10(max) : 0;
  return {
    max,
    floor: max / 10 ** HEAT_DECADES,
    step(usd: number): number {
      if (!(usd > 0) || max === 0) return 0;
      const fraction = (Math.log10(usd) - top + HEAT_DECADES) / HEAT_DECADES;
      return Math.min(HEAT_STEPS, Math.max(1, Math.ceil(fraction * HEAT_STEPS - 1e-9)));
    },
  };
}

// High enough that the weakest band still reads over the panel; low enough that candles show through the strongest.
export const BAND_ALPHA_MIN = 0.1;
export const BAND_ALPHA_MAX = 0.6;

// Geometric so weak levels recede and clusters stand out.
export function bandAlpha(step: number): number {
  const t = (Math.min(HEAT_STEPS, Math.max(1, step)) - 1) / (HEAT_STEPS - 1);
  return BAND_ALPHA_MIN * (BAND_ALPHA_MAX / BAND_ALPHA_MIN) ** t;
}
