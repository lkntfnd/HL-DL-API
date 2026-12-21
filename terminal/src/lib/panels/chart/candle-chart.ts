import {
  CandlestickSeries,
  createChart,
  createSeriesMarkers,
  HistogramSeries,
  LineStyle,
  type IChartApi,
  type IPriceLine,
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
import { rebin, type Profile } from '../_market/profile';
import { TickClearance } from '../_market/tick-clearance';
import { applyMid, type Candle } from './candles';
import { LiqMapPrimitive, type HeatBand } from './liqmap';
import { displayFactor, ProfileOverlay, type ProfileColors } from './profile-overlay';

const INITIAL_BARS = 160;
const VOLUME_ALPHA = 0.75;
// Bars reach 3:1 against the panel in every theme; sell is hatched and the value area gets a strip.
const PROFILE_ALPHA = 0.75;
const VOLUME_TOP = 0.84;
const MARKER_MARGIN_PX = 3;

export interface ChartClick {
  /** Bar start in seconds, or null when the click missed every bar. */
  time: number | null;
  price: number | null;
  markerId: string | null;
  x: number;
  y: number;
}

export interface AlertLine {
  price: number;
  title: string;
}

export interface AlertRequest {
  price: number;
  x: number;
  y: number;
}

export interface CandleChartEvents {
  onHover(candle: Candle | null): void;
  onPrice(price: number | null): void;
  onLast(candle: Candle | null): void;
  onSpacing(px: number): void;
  onClick(click: ChartClick): void;
  onAlertAt(at: AlertRequest): void;
}

const heatFills = (p: Palette) => p.heat.map((c, i) => withAlpha(c, bandAlpha(i + 1)));

const profileColors = (p: Palette): ProfileColors => ({
  buy: withAlpha(p.up, PROFILE_ALPHA),
  sell: withAlpha(p.down, PROFILE_ALPHA),
  cue: p.panel,
  strip: p.text3,
  poc: p.amber,
  active: p.text,
});

export class CandleChart {
  palette: Palette;
  readonly #el: HTMLElement;
  readonly #chart: IChartApi;
  readonly #candles: ISeriesApi<'Candlestick'>;
  readonly #volume: ISeriesApi<'Histogram'>;
  readonly #markers: ISeriesMarkersPluginApi<Time>;
  readonly #liqMap: LiqMapPrimitive;
  readonly #profile: ProfileOverlay;
  readonly #clearance: TickClearance;
  readonly #byTime = new Map<number, Candle>();
  readonly #events: CandleChartEvents;
  #alertSpecs: readonly AlertLine[] = [];
  #alertLines: IPriceLine[] = [];
  #altDown = false;
  #last: Candle | undefined;
  #cursor: number | null = null;
  #cursorPrice: number | null = null;
  #decimals = -1;
  #fitted = false;
  #spacing = 0;

  constructor(el: HTMLElement, events: CandleChartEvents) {
    const p = readPalette(el);
    this.palette = p;
    this.#el = el;
    this.#events = events;
    this.#chart = createChart(el, chartOptions(p, this.#font()));
    this.#clearance = new TickClearance(p.panel);
    this.#candles = this.#chart.addSeries(CandlestickSeries, {
      priceFormat: this.#priceFormat(2),
      ...this.#candleColors(p),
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
    this.#liqMap = new LiqMapPrimitive(heatFills(p), VOLUME_TOP);
    this.#profile = new ProfileOverlay(profileColors(p), VOLUME_TOP);
    this.#candles.attachPrimitive(this.#liqMap);
    this.#candles.attachPrimitive(this.#profile);
    this.#candles.attachPrimitive(this.#clearance);
    this.#chart.subscribeCrosshairMove(this.#onCrosshair);
    this.#chart.subscribeClick(this.#onClick);
    el.addEventListener('pointermove', this.#onPointer);
    el.addEventListener('pointerdown', this.#onPointerDown, true);
    el.addEventListener('contextmenu', this.#onContext);
    this.#chart.timeScale().subscribeVisibleLogicalRangeChange(this.#onRange);
  }

  retheme() {
    const p = readPalette(this.#el);
    this.palette = p;
    this.#chart.applyOptions(chartOptions(p, this.#font()));
    this.#candles.applyOptions(this.#candleColors(p));
    this.#clearance.setBackground(p.panel);
    this.#liqMap.setFills(heatFills(p));
    this.#profile.setColors(profileColors(p));
    this.#volume.setData([...this.#byTime.values()].map((c) => this.#volumeBar(c)));
    this.#drawAlerts();
  }

  setAlertLines(lines: readonly AlertLine[]) {
    this.#alertSpecs = lines;
    this.#drawAlerts();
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
    this.#cursorPrice = candle.close;
    placeCursor(this.#chart, this.#candles, index, candle.time, candle.close);
    this.#events.onHover(candle);
    this.#events.onPrice(candle.close);
  }

  /** Moves the keyboard crosshair to `to` on the current cursor candle, starting one if none. */
  moveCursorPrice(to: (from: number) => number) {
    if (this.#cursor === null) this.moveCursor('last');
    const time = this.#cursor;
    const from = this.#cursorPrice;
    if (time === null || from === null) return;
    const next = to(from);
    this.#cursorPrice = next;
    this.#chart.setCrosshairPosition(next, time as UTCTimestamp, this.#candles);
    this.#events.onPrice(next);
  }

  cursor(): { time: number; price: number } | null {
    return this.#cursor === null || this.#cursorPrice === null
      ? null
      : { time: this.#cursor, price: this.#cursorPrice };
  }

  /** Pixel position of a bar and price inside the chart element. */
  pointOf(time: number, at: number): { x: number; y: number } | null {
    const x = this.#chart.timeScale().timeToCoordinate(time as UTCTimestamp);
    const y = this.#candles.priceToCoordinate(at);
    return x === null || y === null ? null : { x, y };
  }

  clearCursor() {
    this.#cursor = null;
    this.#cursorPrice = null;
    this.#chart.clearCrosshairPosition();
    this.#events.onHover(null);
    this.#events.onPrice(null);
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

  setProfile(profile: Profile | null) {
    this.#profile.setProfile(profile);
  }

  setActiveBucketPrice(price: number | null) {
    this.#profile.setActivePrice(price);
  }

  /** The profile as drawn at the current price scale, with thin buckets merged. */
  displayProfile(profile: Profile): Profile {
    return rebin(profile, displayFactor(this.#candles, profile));
  }

  destroy() {
    this.#chart.unsubscribeCrosshairMove(this.#onCrosshair);
    this.#chart.unsubscribeClick(this.#onClick);
    this.#el.removeEventListener('pointermove', this.#onPointer);
    this.#el.removeEventListener('pointerdown', this.#onPointerDown, true);
    this.#el.removeEventListener('contextmenu', this.#onContext);
    this.#chart.timeScale().unsubscribeVisibleLogicalRangeChange(this.#onRange);
    this.#chart.remove();
  }

  #font() {
    return getComputedStyle(this.#el).getPropertyValue('--font-mono').trim() || 'monospace';
  }

  #candleColors(p: Palette) {
    return {
      upColor: 'rgba(0, 0, 0, 0)',
      borderUpColor: p.up,
      wickUpColor: p.up,
      downColor: p.down,
      borderDownColor: p.down,
      wickDownColor: p.down,
      priceLineColor: p.amber,
    };
  }

  #drawAlerts() {
    for (const line of this.#alertLines) this.#candles.removePriceLine(line);
    const p = this.palette;
    this.#alertLines = this.#alertSpecs.map((spec) =>
      this.#candles.createPriceLine({
        price: spec.price,
        color: p.amber,
        lineWidth: 1,
        lineStyle: LineStyle.Dashed,
        axisLabelVisible: true,
        title: spec.title,
        axisLabelColor: p.amber,
        axisLabelTextColor: p.onAmber,
      }),
    );
  }

  /** The price at a point of the plot, or null on the price axis, the time axis or outside it. */
  #plotPrice(x: number, y: number): number | null {
    const scale = this.#chart.timeScale();
    if (x < 0 || y < 0 || x > scale.width() || y > this.#el.clientHeight - scale.height()) {
      return null;
    }
    return this.#candles.coordinateToPrice(y);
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

  #priceAt(param: MouseEventParams<Time>): number | null {
    return param.point ? this.#candles.coordinateToPrice(param.point.y) : null;
  }

  readonly #onRange = () => {
    const spacing = this.#chart.timeScale().options().barSpacing;
    if (spacing === this.#spacing) return;
    this.#spacing = spacing;
    this.#events.onSpacing(spacing);
  };

  readonly #onPointerDown = (e: PointerEvent) => {
    this.#altDown = e.altKey;
  };

  readonly #onContext = (e: MouseEvent) => {
    const box = this.#el.getBoundingClientRect();
    const x = e.clientX - box.left;
    const y = e.clientY - box.top;
    const at = this.#plotPrice(x, y);
    if (at === null || e.shiftKey) return;
    e.preventDefault();
    this.#events.onAlertAt({ price: at, x, y });
  };

  readonly #onPointer = () => {
    this.#cursor = null;
    this.#cursorPrice = null;
  };

  // Redraws re-emit the crosshair at the resting mouse position; the keyboard cursor wins until the mouse moves.
  readonly #onCrosshair = (param: MouseEventParams<Time>) => {
    if (this.#cursor !== null) {
      this.#events.onHover(this.#byTime.get(this.#cursor) ?? null);
      this.#events.onPrice(this.#cursorPrice);
      return;
    }
    const candle = typeof param.time === 'number' ? this.#byTime.get(param.time) : undefined;
    this.#events.onHover(candle ?? null);
    this.#events.onPrice(this.#priceAt(param));
  };

  readonly #onClick = (param: MouseEventParams<Time>) => {
    if (!param.point) return;
    if (this.#altDown) {
      this.#altDown = false;
      const at = this.#plotPrice(param.point.x, param.point.y);
      if (at !== null) this.#events.onAlertAt({ price: at, x: param.point.x, y: param.point.y });
      return;
    }
    this.#events.onClick({
      time: typeof param.time === 'number' ? param.time : null,
      price: this.#priceAt(param),
      markerId: typeof param.hoveredObjectId === 'string' ? param.hoveredObjectId : null,
      x: param.point.x,
      y: param.point.y,
    });
  };
}
