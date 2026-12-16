import type {
  IChartApi,
  IPrimitivePaneRenderer,
  IPrimitivePaneView,
  ISeriesApi,
  ISeriesPrimitive,
  SeriesAttachedParameter,
  SeriesType,
  Time,
  TickmarksPriceFormatterFn,
} from 'lightweight-charts';

type Target = Parameters<IPrimitivePaneRenderer['draw']>[0];

// Lightweight-charts draws a price axis label as the font size plus 2.5/12 of it above and below.
const LABEL_PAD = 2.5 / 12;

// Clear air kept between the label and the nearest tick text it leaves standing.
const GAP_PX = 2;

/** Tick label rows (axis y in px) that would touch the last-value label or come within 2 px of it. */
export function collidingTicks(
  ticks: readonly number[],
  label: number,
  fontSize: number,
): number[] {
  const reach = (fontSize * (1 + 2 * LABEL_PAD)) / 2 + fontSize / 2 + GAP_PX;
  return ticks.filter((y) => Math.abs(y - label) < reach);
}

/**
 * Blanks every price-axis tick label that the series' last-value label would overlap, so a tick
 * shows whole or not at all. Lightweight-charts has no option for this, and paints this view after
 * the ticks and before the labels.
 */
export class TickClearance implements ISeriesPrimitive<Time> {
  #prices: readonly number[] = [];
  #series: ISeriesApi<SeriesType> | null = null;
  #chart: IChartApi | null = null;
  readonly #background: string;
  readonly #renderer: IPrimitivePaneRenderer = { draw: (target) => this.#draw(target) };
  readonly #views: readonly IPrimitivePaneView[] = [{ renderer: () => this.#renderer }];

  constructor(background: string) {
    this.#background = background;
  }

  /** The series' `priceFormat.tickmarksFormatter`: records which prices the axis labels. */
  tickmarks(format: (price: number) => string): TickmarksPriceFormatterFn {
    return (prices) => {
      this.#prices = prices;
      return prices.map(format);
    };
  }

  attached(param: SeriesAttachedParameter<Time>): void {
    this.#series = param.series;
    this.#chart = param.chart;
  }

  detached(): void {
    this.#series = null;
    this.#chart = null;
  }

  priceAxisPaneViews(): readonly IPrimitivePaneView[] {
    return this.#views;
  }

  #draw(target: Target): void {
    const series = this.#series;
    const chart = this.#chart;
    if (!series || !chart || !series.options().lastValueVisible) return;
    const last = series.lastValueData(false);
    if (last.noData) return;
    const label = series.priceToCoordinate(last.price);
    if (label === null) return;
    const fontSize = chart.options().layout.fontSize;
    const ticks = this.#prices
      .map((p) => series.priceToCoordinate(p))
      .filter((y): y is NonNullable<typeof y> => y !== null);
    const hits = collidingTicks(ticks, label, fontSize);
    if (hits.length === 0) return;
    target.useMediaCoordinateSpace(({ context, mediaSize }) => {
      context.fillStyle = this.#background;
      for (const y of hits) {
        context.fillRect(1, y - fontSize / 2 - 1, mediaSize.width - 1, fontSize + 2);
      }
    });
  }
}
