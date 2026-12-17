import type {
  IPrimitivePaneRenderer,
  IPrimitivePaneView,
  ISeriesApi,
  ISeriesPrimitive,
  SeriesAttachedParameter,
  SeriesType,
  Time,
} from 'lightweight-charts';
import type { components } from '../../api/schema';
import { HEAT_FLOOR_SHARE, heatScale, type HeatScale } from '../_market/heat';

type Target = Parameters<IPrimitivePaneRenderer['draw']>[0];

export interface HeatBand {
  low: number;
  high: number;
  step: number;
}

export function heatBands(levels: readonly components['schemas']['LiqLevel'][]): {
  bands: HeatBand[];
  scale: HeatScale;
} {
  const scale = heatScale(Math.max(0, ...levels.map((l) => l.long_usd + l.short_usd)));
  const floor = scale.max * HEAT_FLOOR_SHARE;
  const bands = levels
    .filter((l) => l.long_usd + l.short_usd >= floor)
    .map((l) => ({
      low: l.price_low,
      high: l.price_high,
      step: scale.step(l.long_usd + l.short_usd),
    }))
    .filter((b) => b.step > 0);
  return { bands, scale };
}

// Draws liquidation bands in price space under the candles and above the volume area, so they pan and zoom with the price scale.
export class LiqMapPrimitive implements ISeriesPrimitive<Time> {
  #bands: readonly HeatBand[] = [];
  #series: ISeriesApi<SeriesType> | null = null;
  #requestUpdate: (() => void) | null = null;
  #fills: readonly string[];
  readonly #clipTop: number;
  readonly #renderer: IPrimitivePaneRenderer = { draw: (target) => this.#draw(target) };
  readonly #views: readonly IPrimitivePaneView[] = [
    { zOrder: () => 'bottom', renderer: () => this.#renderer },
  ];

  constructor(fills: readonly string[], clipTop: number) {
    this.#fills = fills;
    this.#clipTop = clipTop;
  }

  attached(param: SeriesAttachedParameter<Time>): void {
    this.#series = param.series;
    this.#requestUpdate = param.requestUpdate;
  }

  detached(): void {
    this.#series = null;
    this.#requestUpdate = null;
  }

  paneViews(): readonly IPrimitivePaneView[] {
    return this.#views;
  }

  setFills(fills: readonly string[]): void {
    this.#fills = fills;
    this.#requestUpdate?.();
  }

  setBands(bands: readonly HeatBand[]): void {
    this.#bands = bands;
    this.#requestUpdate?.();
  }

  #draw(target: Target): void {
    const series = this.#series;
    if (!series || this.#bands.length === 0) return;
    target.useBitmapCoordinateSpace(({ context, bitmapSize, verticalPixelRatio }) => {
      const floor = Math.round(bitmapSize.height * this.#clipTop);
      for (const band of this.#bands) {
        const top = series.priceToCoordinate(band.high);
        const bottom = series.priceToCoordinate(band.low);
        const fill = this.#fills[band.step - 1];
        if (top === null || bottom === null || !fill) continue;
        const y = Math.round(Math.min(top, bottom) * verticalPixelRatio);
        const h = Math.min(Math.round(Math.abs(bottom - top) * verticalPixelRatio), floor - y);
        if (y >= floor || h <= 0 || y + h < 0) continue;
        context.fillStyle = fill;
        context.fillRect(0, y, bitmapSize.width, Math.max(1, h > 3 ? h - 1 : h));
      }
    });
  }
}
