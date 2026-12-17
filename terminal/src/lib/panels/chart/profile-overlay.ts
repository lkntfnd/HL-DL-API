import type {
  IPrimitivePaneRenderer,
  IPrimitivePaneView,
  ISeriesApi,
  ISeriesPrimitive,
  SeriesAttachedParameter,
  SeriesType,
  Time,
} from 'lightweight-charts';
import {
  bucketIndexAt,
  profileStats,
  rebin,
  type Profile,
  type ProfileStats,
} from '../_market/profile';

type Target = Parameters<IPrimitivePaneRenderer['draw']>[0];

export interface ProfileColors {
  buy: string;
  sell: string;
  cue: string;
  strip: string;
  poc: string;
  active: string;
}

const MAX_SHARE = 0.24;
const MAX_PX = 180;
const MIN_ROW_PX = 4;

// Buckets thinner than a few pixels at the current price scale are merged so every drawn row stays visible.
export function displayFactor(series: ISeriesApi<SeriesType>, profile: Profile): number {
  const first = profile.rows[0];
  if (!first) return 1;
  const a = series.priceToCoordinate(first.price);
  const b = series.priceToCoordinate(first.price + profile.bucketSize);
  if (a === null || b === null) return 1;
  const px = Math.abs(a - b);
  return px >= MIN_ROW_PX ? 1 : Math.ceil(MIN_ROW_PX / Math.max(px, 1e-3));
}

// Price buckets as horizontal bars from the right edge of the price pane, aligned to the price scale.
export class ProfileOverlay implements ISeriesPrimitive<Time> {
  #profile: Profile | null = null;
  #shown: { base: Profile; factor: number; profile: Profile; stats: ProfileStats } | null = null;
  #active: number | null = null;
  #colors: ProfileColors;
  #series: ISeriesApi<SeriesType> | null = null;
  #requestUpdate: (() => void) | null = null;
  readonly #clipTop: number;
  readonly #renderer: IPrimitivePaneRenderer = { draw: (target) => this.#draw(target) };
  readonly #views: readonly IPrimitivePaneView[] = [
    { zOrder: () => 'bottom', renderer: () => this.#renderer },
  ];

  constructor(colors: ProfileColors, clipTop: number) {
    this.#colors = colors;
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

  setProfile(profile: Profile | null): void {
    this.#profile = profile;
    this.#shown = null;
    this.#requestUpdate?.();
  }

  setActivePrice(price: number | null): void {
    if (price === this.#active) return;
    this.#active = price;
    this.#requestUpdate?.();
  }

  setColors(colors: ProfileColors): void {
    this.#colors = colors;
    this.#requestUpdate?.();
  }

  #display(series: ISeriesApi<SeriesType>, base: Profile) {
    const factor = displayFactor(series, base);
    if (this.#shown?.base !== base || this.#shown.factor !== factor) {
      const profile = rebin(base, factor);
      this.#shown = { base, factor, profile, stats: profileStats(profile.rows) };
    }
    return this.#shown;
  }

  #draw(target: Target): void {
    const series = this.#series;
    const base = this.#profile;
    if (!series || !base) return;
    const { profile, stats } = this.#display(series, base);
    if (stats.maxRow <= 0) return;
    const active = this.#active === null ? -1 : bucketIndexAt(profile, this.#active);
    const c = this.#colors;
    target.useBitmapCoordinateSpace(
      ({ context, bitmapSize, verticalPixelRatio, horizontalPixelRatio }) => {
        const floor = Math.round(bitmapSize.height * this.#clipTop);
        const right = bitmapSize.width;
        const span = Math.min(bitmapSize.width * MAX_SHARE, MAX_PX * horizontalPixelRatio);
        let areaTop = Infinity;
        let areaBottom = -Infinity;
        profile.rows.forEach((row, i) => {
          const top = series.priceToCoordinate(row.price + profile.bucketSize);
          const bottom = series.priceToCoordinate(row.price);
          if (top === null || bottom === null) return;
          const y = Math.round(Math.min(top, bottom) * verticalPixelRatio);
          const h = Math.min(Math.round(Math.abs(bottom - top) * verticalPixelRatio), floor - y);
          if (y >= floor || h <= 0 || y + h < 0) return;
          const inner = Math.max(1, h > 3 ? h - 1 : h);
          const total = row.buyUsd + row.sellUsd;
          const len = (total / stats.maxRow) * span;
          const buyLen = total > 0 ? (row.buyUsd / total) * len : 0;
          if (i >= stats.vaLow && i <= stats.vaHigh) {
            areaTop = Math.min(areaTop, y);
            areaBottom = Math.max(areaBottom, y + inner);
          }
          context.fillStyle = c.buy;
          context.fillRect(right - buyLen, y, buyLen, inner);
          context.fillStyle = c.sell;
          context.fillRect(right - len, y, len - buyLen, inner);
          hatch(context, right - len, y, len - buyLen, inner, c.cue, horizontalPixelRatio);
          if (i === stats.poc || i === active) {
            context.strokeStyle = i === active ? c.active : c.poc;
            context.lineWidth = Math.max(1, Math.round(horizontalPixelRatio));
            const half = context.lineWidth / 2;
            context.strokeRect(
              right - span + half,
              y + half,
              span - 2 * half,
              Math.max(1, inner - 2 * half),
            );
          }
        });
        if (areaBottom > areaTop) {
          const strip = Math.max(2, Math.round(3 * horizontalPixelRatio));
          context.fillStyle = c.strip;
          context.fillRect(right - span - strip - 2, areaTop, strip, areaBottom - areaTop);
        }
      },
    );
  }
}

function hatch(
  context: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  color: string,
  ratio: number,
): void {
  if (w < 2 || h < 2) return;
  const step = Math.max(3, Math.round(4 * ratio));
  context.save();
  context.beginPath();
  context.rect(x, y, w, h);
  context.clip();
  context.strokeStyle = color;
  context.lineWidth = Math.max(1, Math.round(ratio));
  context.beginPath();
  for (let sx = Math.floor((x - h) / step) * step; sx < x + w; sx += step) {
    context.moveTo(sx, y + h);
    context.lineTo(sx + h, y);
  }
  context.stroke();
  context.restore();
}
