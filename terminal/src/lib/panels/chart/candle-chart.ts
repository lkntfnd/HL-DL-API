import {
  CandlestickSeries,
  createChart,
  createSeriesMarkers,
  HistogramSeries,
  LineStyle,
  type IChartApi,
  type ISeriesApi,
  type ISeriesMarkersPluginApi,
  type MouseEventParams,
  type SeriesMarkerPrice,
  type Time,
  type UTCTimestamp,
} from 'lightweight-charts';
import { price, priceDecimals } from '../../format';
import { chartOptions } from '../_market/chart';
import { cursorIndex, placeCursor, type CursorMove } from '../_market/cursor';
import { bandAlpha } from '../_market/heat';
import { readPalette, withAlpha, type Palette } from '../_market/palette';
import { TickClearance } from '../_market/tick-clearance';
import { applyMid, type Candle } from './candles';
import { LiqMapPrimitive, type HeatBand } from './liqmap';

const INITIAL_BARS = 160;
const VOLUME_ALPHA = 0.45;
const VOLUME_TOP = 0.84;
const MARKER_MARGIN_PX = 3;

export interface CandleChartEvents {
  onHover(candle: Candle | null): void;
  onLast(candle: Candle | null): void;
  onSpacing(px: number): void;
}

export class CandleChart {
  readonly palette: Palette;
  readonly #chart: IChartApi;
  readonly #candles: ISeriesApi<'Candlestick'>;
  readonly #volume: ISeriesApi<'Histogram'>;
  readonly #markers: ISeriesMarkersPluginApi<Time>;
  readonly #liqMap: LiqMapPrimitive;
  readonly #clearance: TickClearance;
  readonly #byTime = new Map<number, Candle>();
  readonly #events: CandleChartEvents;
  #last: Candle | undefined;
  #cursor: number | null = null;
  #decimals = -1;
  #fitted = false;
  #spacing = 0;

  constructor(el: HTMLElement, events: CandleChartEvents) {
    const p = readPalette(el);
    this.palette = p;
    this.#events = events;
    const font = getComputedStyle(el).getPropertyValue('--font-mono').trim() || 'monospace';
    this.#chart = createChart(el, chartOptions(p, font));
    this.#clearance = new TickClearance(p.panel);
    this.#candles = this.#chart.addSeries(CandlestickSeries, {
      priceFormat: this.#priceFormat(2),
      upColor: 'rgba(0, 0, 0, 0)',
      borderUpColor: p.up,
      wickUpColor: p.up,
      downColor: p.down,
      borderDownColor: p.down,
      wickDownColor: p.down,
      priceLineColor: p.amber,
      priceLineStyle: LineStyle.Dashed,
    });
    this.#candles.priceScale().applyOptions({ scaleMargins: { top: 0.08, bottom: 0.22 } });
    this.#volume = this.#chart.addSeries(HistogramSeries, {
      priceScaleId: 'volume',
      priceFormat: { type: 'volume' },
      lastValueVisible: false,
      priceLineVisible: false,
    });
    this.#chart.priceScale('volume').applyOptions({ scaleMargins: { top: VOLUME_TOP, bottom: 0 } });
    this.#markers = createSeriesMarkers(this.#candles, []);
    this.#liqMap = new LiqMapPrimitive(
      p.heat.map((c, i) => withAlpha(c, bandAlpha(i + 1))),
      VOLUME_TOP,
    );
    this.#candles.attachPrimitive(this.#liqMap);
    this.#candles.attachPrimitive(this.#clearance);
    this.#chart.subscribeCrosshairMove(this.#onCrosshair);
    this.#chart.timeScale().subscribeVisibleLogicalRangeChange(this.#onRange);
  }

  setCandles(candles: readonly Candle[], mid: number | null, now: number, intervalMs: number) {
    this.#byTime.clear();
    for (const c of candles) this.#byTime.set(c.time, c);
    this.#last = candles[candles.length - 1];
    this.#setPrecision();
    this.#candles.setData([...candles]);
    this.#volume.setData(candles.map((c) => this.#volumeBar(c)));
    if (!this.#fitted && candles.length > 0) {
      this.#fitted = true;
      const scale = this.#chart.timeScale();
      if (candles.length > INITIAL_BARS) {
        scale.setVisibleLogicalRange({
          from: candles.length - INITIAL_BARS,
          to: candles.length + 4,
        });
      } else {
        scale.fitContent();
      }
    }
    if (mid !== null) this.live(mid, now, intervalMs);
    else this.#events.onLast(this.#last ?? null);
  }

  live(mid: number, now: number, intervalMs: number) {
    const next = applyMid(this.#last, mid, now, intervalMs);
    if (!next) return;
    this.#last = next;
    this.#byTime.set(next.time, next);
    this.#candles.update(next);
    this.#volume.update(this.#volumeBar(next));
    this.#events.onLast(next);
  }

  range(): { first: number; last: number } | null {
    const first = this.#byTime.keys().next();
    return first.done || !this.#last ? null : { first: first.value, last: this.#last.time };
  }

  moveCursor(move: CursorMove) {
    const times = [...this.#byTime.keys()];
    if (times.length === 0) return;
    const index = cursorIndex(
      times.length,
      this.#cursor === null ? -1 : times.indexOf(this.#cursor),
      move,
    );
    const candle = this.#byTime.get(times[index]!)!;
    this.#cursor = candle.time;
    placeCursor(this.#chart, this.#candles, index, candle.time, candle.close);
    this.#events.onHover(candle);
  }

  clearCursor() {
    this.#cursor = null;
    this.#chart.clearCrosshairPosition();
    this.#events.onHover(null);
  }

  setMarkers(markers: SeriesMarkerPrice<UTCTimestamp>[]) {
    const top = this.#candles.coordinateToPrice(0);
    const below = this.#candles.coordinateToPrice(MARKER_MARGIN_PX);
    const pad = top === null || below === null ? 0 : Math.abs(top - below);
    this.#markers.setMarkers(
      markers.map((m) => ({ ...m, price: m.price + (m.position === 'atPriceTop' ? pad : -pad) })),
    );
  }

  setBands(bands: readonly HeatBand[]) {
    this.#liqMap.setBands(bands);
  }

  destroy() {
    this.#chart.unsubscribeCrosshairMove(this.#onCrosshair);
    this.#chart.timeScale().unsubscribeVisibleLogicalRangeChange(this.#onRange);
    this.#chart.remove();
  }

  #volumeBar(c: Candle) {
    const color = c.close >= c.open ? this.palette.up : this.palette.down;
    return { time: c.time, value: c.volume, color: withAlpha(color, VOLUME_ALPHA) };
  }

  #setPrecision() {
    const ref = this.#last?.close;
    if (ref === undefined) return;
    const decimals = priceDecimals(ref);
    if (decimals === this.#decimals) return;
    this.#decimals = decimals;
    this.#candles.applyOptions({ priceFormat: this.#priceFormat(decimals) });
  }

  #priceFormat(decimals: number) {
    return {
      type: 'custom' as const,
      minMove: 10 ** -decimals,
      formatter: price,
      tickmarksFormatter: this.#clearance.tickmarks(price),
    };
  }

  readonly #onRange = () => {
    const spacing = this.#chart.timeScale().options().barSpacing;
    if (spacing === this.#spacing) return;
    this.#spacing = spacing;
    this.#events.onSpacing(spacing);
  };

  readonly #onCrosshair = (param: MouseEventParams<Time>) => {
    const candle = typeof param.time === 'number' ? this.#byTime.get(param.time) : undefined;
    this.#events.onHover(candle ?? null);
  };
}
