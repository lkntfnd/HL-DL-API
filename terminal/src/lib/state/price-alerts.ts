import { priceDecimals } from '../format';
import type { AlertDirection, PriceAlert } from '../api/price-alerts';

const levelFormat = new Intl.NumberFormat('en-US', { maximumFractionDigits: 8 });

/** A price level as typed: 45,000 or 45,012.5, no padding zeros. */
export const levelText = (value: number): string => levelFormat.format(value);

/** Rounds to the price step the chart shows for a price of this size. */
export function roundToStep(value: number): number {
  return Number(value.toFixed(priceDecimals(value)));
}

export function directionMark(direction: AlertDirection): { arrow: '▲' | '▼'; word: string } {
  return direction === 'above' ? { arrow: '▲', word: 'above' } : { arrow: '▼', word: 'below' };
}

export const lineTitle = (alert: Pick<PriceAlert, 'direction' | 'price'>): string =>
  `${directionMark(alert.direction).arrow} ${levelText(alert.price)}`;

/** Signed distance of the level from the mid, in percent of the mid; null without a usable mid. */
export function distancePct(level: number, mid: number | null | undefined): number | null {
  if (mid === null || mid === undefined || !Number.isFinite(mid) || mid <= 0) return null;
  return ((level - mid) / mid) * 100;
}

export const firedText = (alert: PriceAlert, px: number): string =>
  `${alert.coin} crossed ${directionMark(alert.direction).word} ${levelText(alert.price)} (now ${levelText(px)})`;

export const armedFor = (alerts: readonly PriceAlert[], coin: string): PriceAlert[] =>
  alerts.filter((a) => a.state === 'armed' && a.coin === coin);
