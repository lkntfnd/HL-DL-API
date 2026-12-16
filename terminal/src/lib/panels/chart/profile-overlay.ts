import type {
  IPrimitivePaneRenderer,
  IPrimitivePaneView,
  ISeriesApi,
  ISeriesPrimitive,
  SeriesAttachedParameter,
  SeriesType,
  Time,
} from 'lightweight-charts';
import { profileStats, type Profile, type ProfileStats } from '../_market/profile';

type Target = Parameters<IPrimitivePaneRenderer['draw']>[0];

export interface ProfileColors {
  buy: string;
  sell: string;
  buyDim: string;
  sellDim: string;
  poc: string;
  active: string;
}

const MAX_SHARE = 0.24;
const MAX_PX = 180;

// Price buckets as horizontal bars from the right edge of the price pane, aligned to the price scale.
export class ProfileOverlay implements ISeriesPrimitive<Time> {
  #profile: Profile | null = null;
  #stats: ProfileStats | null = null;
  #active = -1;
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
    this.#stats = profile ? profileStats(profile.rows) : null;
    this.#requestUpdate?.();
  }

  setActive(index: number): void {
    if (index === this.#active) return;
    this.#active = index;
    this.#requestUpdate?.();
  }

  setColors(colors: ProfileColors): void {
    this.#colors = colors;
    this.#requestUpdate?.();
  }

  #draw(target: Target): void {
    const series = this.#series;
    const profile = this.#profile;
    const stats = this.#stats;
    if (!series || !profile || !stats || stats.maxRow <= 0) return;
    const c = this.#colors;
    target.useBitmapCoordinateSpace(
      ({ context, bitmapSize, verticalPixelRatio, horizontalPixelRatio }) => {
        const floor = Math.round(bitmapSize.height * this.#clipTop);
        const right = bitmapSize.width;
        const span = Math.min(bitmapSize.width * MAX_SHARE, MAX_PX * horizontalPixelRatio);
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
          const inArea = i >= stats.vaLow && i <= stats.vaHigh;
          context.fillStyle = inArea ? c.buy : c.buyDim;
          context.fillRect(right - buyLen, y, buyLen, inner);
          context.fillStyle = inArea ? c.sell : c.sellDim;
          context.fillRect(right - len, y, len - buyLen, inner);
          if (i === stats.poc || i === this.#active) {
            context.strokeStyle = i === this.#active ? c.active : c.poc;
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
      },
    );
  }
}
