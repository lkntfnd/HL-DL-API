<script lang="ts">
  import { untrack } from 'svelte';
  import { stream } from '../../api/stream.svelte';
  import { useResource } from '../../data/resource.svelte';
  import { direction, price, signedPercent, size, usd, utcDateTime } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { PanelProps } from '../define';
  import { errorMessage, resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import { levelsQuery } from '../_market/bands';
  import { CURSOR_KEYS } from '../_market/cursor';
  import { bandAlpha, HEAT_STEPS } from '../_market/heat';
  import Segmented from '../_market/Segmented.svelte';
  import { Visibility } from '../_market/visible.svelte';
  import { fit } from '../../ui/fit';
  import { CandleChart } from './candle-chart';
  import {
    candleStart,
    changePct,
    INTERVAL_OPTIONS,
    INTERVALS,
    parseCandles,
    pollMs,
    type Candle,
    type Interval,
  } from './candles';
  import type { ChartSettings } from './def';
  import { heatBands } from './liqmap';
  import { buildMarkers, markerText, type Bar, type ChartEvent, type MarkerKey } from './markers';

  let { panel, symbol, focused }: PanelProps<'CHART', ChartSettings> = $props();

  const LIVE_CAP = 1000;
  const LABEL_MIN_USD = 250_000;
  const LABEL_PX = 64;
  const HISTORY_LIMIT = 500;

  const settings = $derived(panel.settings);
  const interval = $derived<Interval>(settings.interval in INTERVALS ? settings.interval : '15m');
  const spec = $derived(INTERVALS[interval]);
  const visibility = new Visibility();

  const start = $derived.by(() => {
    void symbol;
    return candleStart(interval, Date.now());
  });

  const candles = useResource(
    () =>
      symbol === null || !visibility.visible
        ? null
        : {
            endpoint: '/api/candles/{coin}',
            path: { coin: symbol },
            query: { interval, start_time: start },
          },
    {
      get everyMs() {
        return pollMs(interval);
      },
      parse: parseCandles,
    },
  );

  const levelsArgs = $derived(levelsQuery(settings.bandPct, settings.rangePct));
  const levels = useResource(
    () =>
      symbol === null || !settings.liqMap || !visibility.visible
        ? null
        : { endpoint: '/api/liquidation_levels/{coin}', path: { coin: symbol }, query: levelsArgs },
    { everyMs: 15_000 },
  );

  const liqHistory = useResource(
    () =>
      symbol === null || !settings.liqPrints
        ? null
        : {
            endpoint: '/api/all_liquidations/{file}',
            path: { file: spec.liqFile },
            query: { coin: symbol, min_usd: settings.liqMinUsd, limit: HISTORY_LIMIT },
          },
    { everyMs: 120_000 },
  );

  const whaleHistory = useResource(
    () =>
      symbol === null || !settings.whales
        ? null
        : { endpoint: '/api/whales.json', query: { coin: symbol, limit: HISTORY_LIMIT } },
    { everyMs: 120_000 },
  );

  let live = $state.raw<ChartEvent[]>([]);
  let mid = $state<number | null>(null);

  function frameBatch<T>(apply: (batch: T[]) => void) {
    let queue: T[] = [];
    let frame: number | null = null;
    return {
      push(item: T) {
        queue.push(item);
        frame ??= requestAnimationFrame(() => {
          frame = null;
          const batch = queue;
          queue = [];
          apply(batch);
        });
      },
      cancel() {
        if (frame !== null) cancelAnimationFrame(frame);
      },
    };
  }

  $effect(() => {
    const coin = symbol;
    const wantLiqs = settings.liqPrints;
    const wantWhales = settings.whales;
    live = [];
    if (coin === null) return;
    const batch = frameBatch<ChartEvent>((items) => {
      live = [...items.reverse(), ...live].slice(0, LIVE_CAP);
    });
    const offs: (() => void)[] = [];
    if (wantLiqs) {
      offs.push(
        stream.on('liquidation', (l) => {
          if (l.coin === coin)
            batch.push({ kind: 'liq', side: l.side, notional: l.notional, time: l.time });
        }),
      );
    }
    if (wantWhales) {
      offs.push(
        stream.on('whale_trade', (t) => {
          if (t.coin === coin)
            batch.push({ kind: 'whale', side: t.side, notional: t.notional, time: t.time });
        }),
      );
    }
    return () => {
      batch.cancel();
      for (const off of offs) off();
    };
  });

  $effect(() => {
    const coin = symbol;
    mid = null;
    if (coin === null) return;
    const batch = frameBatch<number>((mids) => (mid = mids[mids.length - 1] ?? null));
    const off = stream.on('mids', (e) => {
      const m = e.mids[coin];
      if (m !== undefined) batch.push(m);
    });
    return () => {
      batch.cancel();
      off();
    };
  });

  const eventKey = (e: ChartEvent) => `${e.kind}|${e.side}|${e.time}|${e.notional}`;

  const events = $derived.by(() => {
    const seen = new Set<string>();
    const out: ChartEvent[] = [];
    const add = (e: ChartEvent) => {
      const key = eventKey(e);
      if (seen.has(key)) return;
      seen.add(key);
      out.push(e);
    };
    for (const e of live) {
      if (e.kind === 'whale' || e.notional >= settings.liqMinUsd) add(e);
    }
    if (settings.liqPrints) {
      for (const l of liqHistory.data?.data ?? []) {
        add({ kind: 'liq', side: l.side, notional: l.notional, time: l.time });
      }
    }
    if (settings.whales) {
      for (const t of whaleHistory.data?.data ?? []) {
        add({ kind: 'whale', side: t.side, notional: t.notional, time: t.time });
      }
    }
    return out;
  });

  let chart = $state.raw<CandleChart | null>(null);
  let hover = $state.raw<Candle | null>(null);
  let last = $state.raw<Candle | null>(null);
  let range = $state.raw<{ first: number; last: number } | null>(null);
  let spacing = $state(6);

  function syncRange(c: CandleChart) {
    const next = c.range();
    if (next?.first !== range?.first || next?.last !== range?.last) range = next;
  }

  function mount(el: HTMLElement) {
    const instance = new CandleChart(el, {
      onHover: (c) => (hover = c),
      onLast: (c) => (last = c),
      onSpacing: (px) => (spacing = px),
    });
    chart = instance;
    return () => {
      instance.destroy();
      if (chart === instance) chart = null;
      hover = null;
      last = null;
      range = null;
    };
  }

  $effect(() => {
    const c = chart;
    const data = candles.data;
    if (!c || !data) return;
    untrack(() => {
      c.setCandles(data, mid, Date.now(), spec.ms);
      syncRange(c);
    });
  });

  $effect(() => {
    const c = chart;
    const m = mid;
    if (!c || m === null) return;
    untrack(() => {
      c.live(m, Date.now(), spec.ms);
      syncRange(c);
    });
  });

  const lastTime = $derived(last?.time);
  const lastHigh = $derived(last?.high);
  const lastLow = $derived(last?.low);
  const bars = $derived.by((): Bar[] => {
    const data = range ? (candles.data ?? []) : [];
    if (lastTime === undefined || lastHigh === undefined || lastLow === undefined) return data;
    const live = { time: lastTime, high: lastHigh, low: lastLow };
    const tail = data[data.length - 1];
    if (!tail || tail.time < lastTime) return [...data, live];
    return tail.time === lastTime ? [...data.slice(0, -1), live] : data;
  });

  const plan = $derived(
    chart
      ? buildMarkers(
          events,
          spec.ms,
          bars,
          { up: chart.palette.up, down: chart.palette.down, amber: chart.palette.amber },
          { spacing, labelMinUsd: LABEL_MIN_USD, labelPx: LABEL_PX },
        )
      : null,
  );
  $effect(() => chart?.setMarkers(plan?.markers ?? []));

  const FLOW_KEYS: readonly MarkerKey[] = ['liq-long', 'liq-short', 'whale-buy', 'whale-sell'];
  const shownFlow = $derived.by(() => {
    const bar = shown ? plan?.totals.get(shown.time) : undefined;
    return bar ? FLOW_KEYS.filter((k) => bar[k] > 0).map((k) => markerText(k, bar[k])) : [];
  });

  const overlay = $derived(settings.liqMap && levels.data ? heatBands(levels.data.levels) : null);
  $effect(() => chart?.setBands(overlay?.bands ?? []));

  const mapNote = $derived.by(() => {
    if (!settings.liqMap) return null;
    if (levels.error) {
      return levels.error.code === 'no_price'
        ? 'Waiting for a price from the server.'
        : errorMessage(levels.error);
    }
    if (!levels.data) return 'Loading the map.';
    if (levels.data.positions === 0) {
      return `No tracked ${levels.data.coin} position liquidates within ±${levels.data.range_pct}%.`;
    }
    return null;
  });

  const shown = $derived(hover ?? last);
  const candleCount = $derived(range ? (candles.data?.length ?? 0) : 0);
  const cursorIndex = $derived.by(() => {
    const at = hover && candles.data ? candles.data.findIndex((c) => c.time === hover?.time) : -1;
    return at < 0 ? Math.max(0, candleCount - 1) : at;
  });
  const valueText = $derived(
    shown
      ? `${utcDateTime(shown.time * 1000)} UTC, open ${price(shown.open)}, high ${price(shown.high)}, low ${price(shown.low)}, close ${price(shown.close)}, ${signedPercent(changePct(shown))}, volume ${size(shown.volume)}${shownFlow.length > 0 ? `, prints ${shownFlow.join(' ')}` : ''}`
      : 'No candle',
  );

  const body = $derived.by((): BodyState => {
    if (symbol === null) return { kind: 'no-symbol' };
    return resourceState(candles, {
      what: `${symbol} ${interval} candles`,
      isEmpty: (data) => data.length === 0,
      empty: `Hyperliquid returned no ${symbol} candles at ${interval} for this range.`,
    });
  });

  function save(patch: Partial<ChartSettings>) {
    workspaces.updateSettings(panel.id, patch);
  }

  function onPlotKey(e: KeyboardEvent) {
    const move = CURSOR_KEYS[e.key];
    if (move) {
      e.preventDefault();
      chart?.moveCursor(move);
    } else if (e.key === 'Escape') {
      chart?.clearCursor();
    }
  }
</script>

<div class="host" {@attach visibility.attach}>
  <PanelFrame
    panel={panel as PanelInstance}
    {symbol}
    {focused}
    {body}
    updated={candles.lastUpdated}
    stale={candles.stale}
  >
    {#snippet controls()}
      <Segmented
        label="Candle interval"
        value={interval}
        options={INTERVAL_OPTIONS}
        onchange={(v) => save({ interval: v })}
        fit={2}
      />
    {/snippet}
    {#snippet children()}
      <div class="layout">
        <div class="readout" aria-live="off" {@attach fit}>
          {#if shown}
            <span class="when" data-fit="5">
              {hover ? utcDateTime(shown.time * 1000).slice(5, 16) : 'LAST'}
            </span>
            <span data-fit="4"><b>O</b>{price(shown.open)}</span>
            <span data-fit="3"><b>H</b>{price(shown.high)}</span>
            <span data-fit="3"><b>L</b>{price(shown.low)}</span>
            <span><b>C</b>{price(shown.close)}</span>
            <span class={direction(changePct(shown))}>{signedPercent(changePct(shown))}</span>
            <span data-fit="2"><b>V</b>{size(shown.volume)}</span>
            {#each shownFlow as text (text)}
              <span class="flow" data-fit="1">{text}</span>
            {/each}
          {/if}
        </div>
        <div class="legend" role="group" aria-label="Overlays">
          <button
            type="button"
            aria-pressed={settings.liqMap}
            onclick={() => save({ liqMap: !settings.liqMap })}
          >
            LIQ MAP
          </button>
          {#if mapNote}
            <span class="note">{mapNote}</span>
          {:else if overlay}
            <span class="ramp" aria-hidden="true">
              {#each { length: HEAT_STEPS } as _, i (i)}
                <i data-heat={i + 1} style:opacity={bandAlpha(i + 1)}></i>
              {/each}
            </span>
            <span class="note">
              {usd(overlay.scale.floor)} to {usd(overlay.scale.max)} per band, longs below, shorts above
            </span>
          {/if}
          <button
            type="button"
            aria-pressed={settings.liqPrints}
            onclick={() => save({ liqPrints: !settings.liqPrints })}
          >
            <svg viewBox="0 0 16 8" width="16" height="8" aria-hidden="true">
              <path d="M1 1h6L4 7z" class="down" />
              <path d="M9 7h6l-3-6z" class="up" />
            </svg>
            LIQ L/S ≥{usd(settings.liqMinUsd)}
          </button>
          <button
            type="button"
            aria-pressed={settings.whales}
            onclick={() => save({ whales: !settings.whales })}
          >
            <svg viewBox="0 0 16 8" width="16" height="8" aria-hidden="true">
              <circle cx="4" cy="4" r="3" />
              <rect x="9" y="1" width="6" height="6" />
            </svg>
            WHALE +BUY −SELL
          </button>
        </div>
        <div
          class="plot"
          role="slider"
          tabindex="0"
          aria-label="{symbol} {interval} candles. Left and Right step through candles, Home and End jump, Escape returns to the last candle."
          aria-valuemin={0}
          aria-valuemax={Math.max(0, candleCount - 1)}
          aria-valuenow={cursorIndex}
          aria-valuetext={valueText}
          onkeydown={onPlotKey}
          onblur={() => chart?.clearCursor()}
          {@attach mount}
        ></div>
      </div>
    {/snippet}
  </PanelFrame>
</div>

<style>
  .host {
    display: flex;
    flex: 1 1 auto;
    min-width: 0;
    min-height: 0;
  }
  .layout {
    display: grid;
    grid-template-rows: var(--bar-h) max(var(--row-h), 24px) minmax(0, 1fr);
    height: 100%;
    min-height: 12rem;
  }
  .readout,
  .legend {
    display: flex;
    align-items: center;
    gap: var(--space-5);
    padding: 0 var(--space-4);
    white-space: nowrap;
    overflow: hidden;
  }
  .readout {
    border-bottom: 1px solid var(--rule);
    color: var(--text);
  }
  .readout > * {
    flex-shrink: 0;
  }
  .readout b {
    margin-right: var(--space-2);
    color: var(--text-3);
    font-weight: 400;
  }
  .when {
    color: var(--amber);
  }
  .flow {
    color: var(--text-2);
  }
  .up {
    color: var(--up);
    fill: var(--up);
  }
  .down {
    color: var(--down);
    fill: var(--down);
  }
  .legend {
    gap: var(--space-4);
    font-size: var(--fs-1);
    color: var(--text-2);
  }
  .legend button {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: calc(var(--row-h) - 2px);
    padding: 0 var(--space-2);
    background: transparent;
    border: 1px solid var(--rule-strong);
    color: var(--text-3);
    font-size: var(--fs-1);
  }
  .legend button::after {
    content: '';
    position: absolute;
    inset: -3px 0;
  }
  .legend button[aria-pressed='true'] {
    border-color: var(--amber);
    background: var(--amber-wash);
    color: var(--text);
  }
  .legend button:hover {
    color: var(--text);
  }
  .legend svg {
    fill: var(--amber);
  }
  .note {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ramp {
    display: inline-flex;
    gap: 1px;
  }
  .ramp i {
    width: 10px;
    height: 8px;
  }
  .ramp i[data-heat='1'] {
    background: var(--heat-1);
  }
  .ramp i[data-heat='2'] {
    background: var(--heat-2);
  }
  .ramp i[data-heat='3'] {
    background: var(--heat-3);
  }
  .ramp i[data-heat='4'] {
    background: var(--heat-4);
  }
  .ramp i[data-heat='5'] {
    background: var(--heat-5);
  }
  .ramp i[data-heat='6'] {
    background: var(--heat-6);
  }
  .plot {
    position: relative;
    min-height: 0;
  }
  .plot:focus-visible {
    outline: 1px solid var(--amber);
    outline-offset: -1px;
  }
</style>
