import {
  createChart,
  HistogramSeries,
  LineSeries,
  LineStyle,
  type IChartApi,
  type IPriceLine,
  type ISeriesApi,
  type MouseEventParams,
  type Time,
} from 'lightweight-charts';
import { signedUsd } from '../../format';
import { chartOptions } from '../_market/chart';
import { cursorIndex, placeCursor, type CursorMove } from '../_market/cursor';
import { readPalette, type Palette } from '../_market/palette';
import { TickClearance } from '../_market/tick-clearance';
import { cvdLine, deltaBars, type FlowPoint } from './cvd';

export class FlowChart {
  palette: Palette;
  readonly #el: HTMLElement;
  readonly #chart: IChartApi;
  readonly #cvd: ISeriesApi<'Line'>;
  readonly #delta: ISeriesApi<'Histogram'>;
  readonly #zero: IPriceLine;
  readonly #clearance: TickClearance;
  #points: readonly FlowPoint[] = [];
  readonly #byTime = new Map<number, FlowPoint>();
  readonly #onHover: (point: FlowPoint | null) => void;
  #fitted = false;
  #cursor: number | null = null;

  constructor(el: HTMLElement, onHover: (point: FlowPoint | null) => void) {
    const p = readPalette(el);
    this.palette = p;
    this.#el = el;
    this.#onHover = onHover;
    this.#chart = createChart(el, this.#options(p));
    const clearance = new TickClearance(p.panel);
    this.#clearance = clearance;
    this.#cvd = this.#chart.addSeries(LineSeries, {
      priceFormat: {
        type: 'custom',
        minMove: 1,
        formatter: signedUsd,
        tickmarksFormatter: clearance.tickmarks(signedUsd),
      },
      color: p.text,
      lineWidth: 2,
      priceLineColor: p.amber,
      priceLineStyle: LineStyle.Dashed,
    });
    this.#cvd.attachPrimitive(clearance);
    this.#zero = this.#cvd.createPriceLine({
      price: 0,
      color: p.text3,
      lineWidth: 1,
      lineStyle: LineStyle.Dashed,
      axisLabelVisible: false,
      title: '',
    });
    this.#delta = this.#chart.addSeries(
      HistogramSeries,
      {
        priceFormat: { type: 'custom', minMove: 1, formatter: signedUsd },
        priceLineVisible: false,
        lastValueVisible: false,
      },
      1,
    );
    const panes = this.#chart.panes();
    panes[0]?.setStretchFactor(0.68);
    panes[1]?.setStretchFactor(0.32);
    this.#chart.subscribeCrosshairMove(this.#onCrosshair);
  }

  retheme() {
    const p = readPalette(this.#el);
    this.palette = p;
    this.#chart.applyOptions(this.#options(p));
    this.#clearance.setBackground(p.panel);
    this.#cvd.applyOptions({ color: p.text, priceLineColor: p.amber });
    this.#zero.applyOptions({ color: p.text3 });
    this.#delta.setData(deltaBars(this.#points, p.up, p.down));
  }

  #options(p: Palette) {
    const font = getComputedStyle(this.#el).getPropertyValue('--font-mono').trim() || 'monospace';
    return {
      ...chartOptions(p, font),
      rightPriceScale: {
        borderColor: p.rule,
        entireTextOnly: true,
        scaleMargins: { top: 0.12, bottom: 0.08 },
      },
    };
  }

  setPoints(points: readonly FlowPoint[]) {
    this.#points = points;
    this.#byTime.clear();
    for (const point of points) this.#byTime.set(point.time, point);
    this.#cvd.setData(cvdLine(points));
    this.#delta.setData(deltaBars(points, this.palette.up, this.palette.down));
    if (!this.#fitted && points.length > 0) {
      this.#fitted = true;
      this.#chart.timeScale().fitContent();
    }
  }

  moveCursor(move: CursorMove) {
    const points = [...this.#byTime.values()];
    if (points.length === 0) return;
    const at = this.#cursor === null ? -1 : points.findIndex((p) => p.time === this.#cursor);
    const index = cursorIndex(points.length, at, move);
    const point = points[index]!;
    this.#cursor = point.time;
    placeCursor(this.#chart, this.#cvd, index, point.time, point.cvd);
    this.#onHover(point);
  }

  clearCursor() {
    this.#cursor = null;
    this.#chart.clearCrosshairPosition();
    this.#onHover(null);
  }

  destroy() {
    this.#chart.unsubscribeCrosshairMove(this.#onCrosshair);
    this.#chart.remove();
  }

  readonly #onCrosshair = (param: MouseEventParams<Time>) => {
    const point = typeof param.time === 'number' ? this.#byTime.get(param.time) : undefined;
    this.#onHover(point ?? null);
  };
}
