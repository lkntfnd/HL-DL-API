<script lang="ts">
  import { untrack } from 'svelte';
  import type { components } from '../../api/schema';
  import { stream } from '../../api/stream.svelte';
  import { openWallet } from '../../command/open-wallet';
  import { useResource } from '../../data/resource.svelte';
  import { direction, price, signedPercent, size, usd, utcDateTime } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import { theme } from '../../theme/theme.svelte';
  import type { PanelProps } from '../define';
  import { errorMessage, resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import BandPositions from '../_market/BandPositions.svelte';
  import BandReadout from '../_market/BandReadout.svelte';
  import { bandAt, buildLadder, describeBand, levelsQuery, type Band } from '../_market/bands';
  import BucketReadout from '../_market/BucketReadout.svelte';
  import { CURSOR_KEYS } from '../_market/cursor';
  import { bandAlpha, HEAT_FLOOR_SHARE, HEAT_STEPS } from '../_market/heat';
  import { EMPTY_BAND, Notice } from '../_market/notice.svelte';
  import NoticeLine from '../_market/NoticeLine.svelte';
  import type { Palette } from '../_market/palette';
  import Popover from '../_market/Popover.svelte';
  import {
    bucketIndexAt,
    bucketReadout,
    coveredMinutes,
    describeBucket,
    parseProfile,
    PROFILE_WINDOW_MS,
    PROFILE_WINDOWS,
    profileStats,
    type ProfileWindow,
  } from '../_market/profile';
  import Segmented from '../_market/Segmented.svelte';
  import { Visibility } from '../_market/visible.svelte';
  import { learnIdentities, type Identity } from '../_positions/wallet';
  import { tradeIdentities } from '../whales/trades';
  import { armedFor, directionMark, lineTitle } from '../../state/price-alerts';
  import { priceAlerts } from '../../state/price-alerts.svelte';
  import { fit } from '../../ui/fit';
  import AlertForm from './AlertForm.svelte';
  import { CandleChart, type ChartClick } from './candle-chart';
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
  import { buildMarkers, markerText, type Bar, type MarkerKey } from './markers';
  import { eventKey, printsInBar, type ChartEvent } from './prints';
  import PrintsList from './PrintsList.svelte';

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

  type Liquidation = components['schemas']['Liquidation'];
  type WhaleTrade = components['schemas']['Trade'];

  const liqEvent = (l: Liquidation): ChartEvent => ({
    kind: 'liq',
    side: l.side,
    notional: l.notional,
    time: l.time,
    px: l.px,
    sz: l.sz,
    exchange: l.exchange,
    user: l.user,
  });
  const whaleEvent = (t: WhaleTrade): ChartEvent => ({
    kind: 'whale',
    side: t.side,
    notional: t.notional,
    time: t.time,
    px: t.px,
    sz: t.sz,
    buyer: t.buyer,
    seller: t.seller,
  });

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
          if (l.coin === coin) batch.push(liqEvent(l));
        }),
      );
    }
    if (wantWhales) {
      offs.push(
        stream.on('whale_trade', (t) => {
          if (t.coin === coin) batch.push(whaleEvent(t));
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
      for (const l of liqHistory.data?.data ?? []) add(liqEvent(l));
    }
    if (settings.whales) {
      for (const t of whaleHistory.data?.data ?? []) add(whaleEvent(t));
    }
    return out;
  });

  const identities = $derived.by((): ReadonlyMap<string, Identity> => {
    const entries: [string, Identity][] = [];
    for (const l of liqHistory.data?.data ?? []) {
      if (l.user) entries.push([l.user, { label: l.label ?? null, tags: l.tags ?? [] }]);
    }
    entries.push(...tradeIdentities(whaleHistory.data?.data ?? []));
    return learnIdentities(new Map(), entries);
  });

  let chart = $state.raw<CandleChart | null>(null);
  let palette = $state.raw<Palette | null>(null);
  let plotEl = $state<HTMLElement>();
  let hoverPrice = $state<number | null>(null);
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
      onPrice: (p) => (hoverPrice = p),
      onLast: (c) => (last = c),
      onSpacing: (px) => (spacing = px),
      onClick: onChartClick,
      onAlertAt: (at) => openAlert(at.price, at.x, at.y),
    });
    chart = instance;
    palette = instance.palette;
    plotEl = el;
    return () => {
      instance.destroy();
      if (chart === instance) chart = null;
      hover = null;
      hoverPrice = null;
      last = null;
      range = null;
    };
  }

  $effect(() => {
    if (theme.revision === 0) return;
    const c = untrack(() => chart);
    if (!c) return;
    c.retheme();
    palette = c.palette;
  });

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
    palette
      ? buildMarkers(
          events,
          spec.ms,
          bars,
          { up: palette.up, down: palette.down, amber: palette.amber },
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

  const ladder = $derived(
    settings.liqMap && levels.data
      ? buildLadder(
          levels.data.mark_px,
          levels.data.band_pct,
          levels.data.range_pct,
          levels.data.levels,
        )
      : null,
  );
  const hoverBand = $derived(ladder && hoverPrice !== null ? bandAt(ladder, hoverPrice) : null);

  const bucketWindow = $derived<ProfileWindow>(
    PROFILE_WINDOWS.includes(settings.bucketWindow) ? settings.bucketWindow : '4h',
  );
  const bucketCount = $derived(
    Math.min(200, Math.max(10, Math.round(Number(settings.bucketCount) || 80))),
  );
  const profile = useResource(
    () =>
      symbol === null || !settings.buckets || !visibility.visible
        ? null
        : {
            endpoint: '/api/volume_profile/{coin}',
            path: { coin: symbol },
            query: { buckets: bucketCount, window: bucketWindow },
          },
    { everyMs: 15_000, parse: parseProfile },
  );
  const shownProfile = $derived(settings.buckets ? profile.data : null);
  $effect(() => chart?.setProfile(shownProfile));
  const profileTotal = $derived(shownProfile ? profileStats(shownProfile.rows).total : 0);
  const hoverBucket = $derived.by(() => {
    if (!chart || !shownProfile || hoverPrice === null) return null;
    const drawn = chart.displayProfile(shownProfile);
    return bucketReadout(drawn, bucketIndexAt(drawn, hoverPrice), profileTotal);
  });
  $effect(() => chart?.setActiveBucketPrice(hoverBucket ? hoverPrice : null));

  const span = (minutes: number) =>
    minutes < 60 ? `${minutes}m` : `${Math.floor(minutes / 60)}h ${minutes % 60}m`;

  const bucketNote = $derived.by(() => {
    if (!settings.buckets) return null;
    if (profile.error) return `Price buckets: ${errorMessage(profile.error)}`;
    if (!profile.data) return 'Loading price buckets.';
    if (profileTotal === 0) return `No ${symbol} trades in the last ${bucketWindow} yet.`;
    const minutes = coveredMinutes(profile.data, PROFILE_WINDOW_MS[bucketWindow], Date.now());
    if (minutes !== null) {
      return `Buckets hold ${span(minutes)} of ${bucketWindow} so far; the server is still filling the window.`;
    }
    return null;
  });

  type Pop =
    | { kind: 'prints'; time: number; x: number; y: number }
    | { kind: 'alert'; price: number; x: number; y: number }
    | { kind: 'band'; band: Band; coin: string; x: number; y: number };
  let pop = $state.raw<Pop | null>(null);
  const popPrints = $derived(pop?.kind === 'prints' ? printsInBar(events, pop.time, spec.ms) : []);

  $effect(() => {
    void symbol;
    void interval;
    pop = null;
  });

  const TOP_KEYS: readonly MarkerKey[] = ['liq-long', 'whale-sell'];
  const BOTTOM_KEYS: readonly MarkerKey[] = ['liq-short', 'whale-buy'];

  // Markers sit above the high or below the low; a click there on a bar with prints on that side means the marker.
  function markerTimeAt(c: ChartClick): number | null {
    if (c.markerId !== null) {
      const time = Number(c.markerId.split('|')[0]);
      return Number.isFinite(time) ? time : null;
    }
    if (c.time === null || c.price === null) return null;
    const totals = plan?.totals.get(c.time);
    const bar = bars.find((b) => b.time === c.time);
    if (!totals || !bar) return null;
    const keys = c.price > bar.high ? TOP_KEYS : c.price < bar.low ? BOTTOM_KEYS : [];
    return keys.some((k) => totals[k] > 0) ? c.time : null;
  }

  const notice = new Notice();
  $effect(() => () => notice.clear());

  function openBand(at: number | null, x: number, y: number): 'opened' | 'empty' | 'none' {
    const band = ladder && at !== null ? bandAt(ladder, at) : null;
    if (!band || symbol === null) return 'none';
    if (band.positions === 0) return 'empty';
    notice.clear();
    pop = { kind: 'band', band, coin: symbol, x, y };
    return 'opened';
  }

  function onChartClick(c: ChartClick) {
    const time = markerTimeAt(c);
    if (time !== null) {
      notice.clear();
      pop = { kind: 'prints', time, x: c.x, y: c.y };
      return;
    }
    if (openBand(c.price, c.x, c.y) === 'empty') notice.show(EMPTY_BAND);
  }

  function openFromCursor(prefer: 'prints' | 'band') {
    const cursor = chart?.cursor();
    if (!chart || !cursor) return;
    const at = chart.pointOf(cursor.time, cursor.price) ?? { x: 0, y: 0 };
    const hasPrints = printsInBar(events, cursor.time, spec.ms).length > 0;
    if (prefer === 'prints' && hasPrints) {
      notice.clear();
      pop = { kind: 'prints', time: cursor.time, ...at };
      return;
    }
    const band = openBand(cursor.price, at.x, at.y);
    if (band === 'opened') return;
    if (hasPrints) {
      notice.clear();
      pop = { kind: 'prints', time: cursor.time, ...at };
    } else if (band === 'empty') {
      notice.show(EMPTY_BAND);
    }
  }

  const armed = $derived(
    settings.alerts && symbol !== null ? armedFor(priceAlerts.alerts, symbol) : [],
  );
  $effect(() =>
    chart?.setAlertLines(
      armed.map((a) => ({ price: a.price, title: `${directionMark(a.direction).arrow} ALERT` })),
    ),
  );

  function openAlert(at: number, x: number, y: number) {
    if (symbol === null) return;
    notice.clear();
    pop = { kind: 'alert', price: at, x, y };
  }

  function openAlertFromCursor() {
    if (!chart) return;
    if (!chart.cursor()) chart.moveCursor('last');
    const cursor = chart.cursor();
    if (!cursor) return;
    const at = chart.pointOf(cursor.time, cursor.price) ?? { x: 0, y: 0 };
    openAlert(cursor.price, at.x, at.y);
  }

  function alertCreated(text: string) {
    pop = null;
    notice.show(text);
    plotEl?.focus();
  }

  function openWalletFromPopover(address: string) {
    pop = null;
    openWallet(address, panel.id);
  }

  function priceStep(from: number): number {
    const band = ladder?.bands[0];
    if (band) return band.high - band.low;
    if (shownProfile && chart) return chart.displayProfile(shownProfile).bucketSize;
    return Math.max(Math.abs(from) * 0.001, 1e-9);
  }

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
  const fmt = { price, usd };
  const valueText = $derived(
    shown
      ? [
          `${utcDateTime(shown.time * 1000)} UTC, open ${price(shown.open)}, high ${price(shown.high)}, low ${price(shown.low)}, close ${price(shown.close)}, ${signedPercent(changePct(shown))}, volume ${size(shown.volume)}${shownFlow.length > 0 ? `, prints ${shownFlow.join(' ')}. Enter lists them` : ''}.`,
          hoverPrice !== null ? `Cursor at ${price(hoverPrice)}.` : '',
          hoverBand ? `Liquidation band ${describeBand(hoverBand, fmt)}` : '',
          hoverBucket ? `Price bucket ${describeBucket(hoverBucket, fmt)}` : '',
        ]
          .filter(Boolean)
          .join(' ')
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
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const move = CURSOR_KEYS[e.key];
    if (move) {
      e.preventDefault();
      chart?.moveCursor(move);
    } else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      const sign = e.key === 'ArrowUp' ? 1 : -1;
      chart?.moveCursorPrice((from) => from + sign * priceStep(from));
    } else if (e.key === 'Enter') {
      e.preventDefault();
      openFromCursor('prints');
    } else if (e.key === 'b' || e.key === 'B') {
      e.preventDefault();
      openFromCursor('band');
    } else if (e.key === 'a' || e.key === 'A') {
      e.preventDefault();
      openAlertFromCursor();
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
        <div class="legend">
          <div class="toggles" role="group" aria-label="Overlays">
            <button
              type="button"
              aria-pressed={settings.liqMap}
              onclick={() => save({ liqMap: !settings.liqMap })}
            >
              LIQ MAP
            </button>
            <button
              type="button"
              aria-pressed={settings.alerts}
              onclick={() => save({ alerts: !settings.alerts })}
            >
              <svg viewBox="0 0 16 8" width="16" height="8" aria-hidden="true">
                <path d="M0 4h4M6 4h4M12 4h4" class="line" />
              </svg>
              ALERTS
            </button>
            <button
              type="button"
              aria-pressed={settings.buckets}
              onclick={() => save({ buckets: !settings.buckets })}
            >
              <svg viewBox="0 0 16 8" width="16" height="8" aria-hidden="true">
                <rect x="6" y="0" width="10" height="3" class="up" />
                <rect x="2" y="5" width="14" height="3" class="down" />
              </svg>
              BUCKETS {bucketWindow}
            </button>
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
          {#if overlay && !mapNote}
            <span class="scale">
              <span class="ramp" aria-hidden="true">
                {#each { length: HEAT_STEPS } as _, i (i)}
                  <i data-heat={i + 1} style:opacity={bandAlpha(i + 1)}></i>
                {/each}
              </span>
              <span class="note">
                {usd(overlay.scale.max * HEAT_FLOOR_SHARE)} to {usd(overlay.scale.max)} per band, longs
                below, shorts above
              </span>
            </span>
          {/if}
          <span class="status" role="status">
            {#if mapNote}<span class="note">{mapNote}</span>{/if}
            {#if bucketNote}<span class="note">{bucketNote}</span>{/if}
          </span>
        </div>
        <div class="plot-wrap">
          <div
            class="plot"
            role="slider"
            tabindex="0"
            aria-label="{symbol} {interval} candles. Left and Right step through candles, Up and Down move the price cursor, Home and End jump, Enter lists the prints of the candle, B lists the positions liquidating at the cursor price, A sets a price alert at the cursor price, Escape returns to the last candle."
            aria-valuemin={0}
            aria-valuemax={Math.max(0, candleCount - 1)}
            aria-valuenow={cursorIndex}
            aria-valuetext={valueText}
            onkeydown={onPlotKey}
            onblur={(e) => {
              if (!(
                e.relatedTarget instanceof Node &&
                e.currentTarget.parentElement?.contains(e.relatedTarget)
              ))
                chart?.clearCursor();
            }}
            {@attach mount}
          ></div>
          <NoticeLine {notice} />
          {#if (hoverBand || hoverBucket) && !pop && !notice.text}
            <div class="hover" aria-hidden="true">
              {#if hoverBand}
                <div class="line" {@attach fit}>
                  <span class="tag">LIQ</span>
                  <BandReadout band={hoverBand} fit />
                </div>
              {/if}
              {#if hoverBucket}
                <div class="line" {@attach fit}>
                  <span class="tag">VOL</span>
                  <BucketReadout bucket={hoverBucket} fit />
                </div>
              {/if}
            </div>
          {/if}
          {#if pop && symbol}
            <Popover
              x={pop.x}
              y={pop.y}
              title={pop.kind === 'prints'
                ? `${symbol} prints, ${utcDateTime(pop.time * 1000).slice(5, 16)} UTC bar`
                : pop.kind === 'alert'
                  ? `${symbol} price alert`
                  : `${symbol} positions liquidating at ${price(pop.band.low)}–${price(pop.band.high)}`}
              returnTo={plotEl ?? null}
              onclose={() => (pop = null)}
            >
              {#if pop.kind === 'prints'}
                {#if popPrints.length > 0}
                  <PrintsList prints={popPrints} {identities} onopen={openWalletFromPopover} />
                {:else}
                  <p class="pop-note">The prints of this bar are no longer loaded.</p>
                {/if}
              {:else if pop.kind === 'alert'}
                <AlertForm
                  coin={symbol}
                  price={pop.price}
                  {mid}
                  oncreated={(a) => alertCreated(`Alert set: ${a.coin} ${lineTitle(a)}`)}
                  oncancel={() => {
                    pop = null;
                    plotEl?.focus();
                  }}
                />
              {:else}
                <BandPositions coin={pop.coin} band={pop.band} onopen={openWalletFromPopover} />
              {/if}
            </Popover>
          {/if}
        </div>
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
    grid-template-rows: var(--bar-h) auto minmax(0, 1fr);
    height: 100%;
  }
  .readout {
    display: flex;
    align-items: center;
    gap: var(--space-5);
    padding: 0 var(--space-4);
    white-space: nowrap;
    overflow: hidden;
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
  .legend,
  .toggles,
  .status,
  .scale {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-4);
    min-width: 0;
  }
  .legend {
    min-height: max(var(--row-h), 24px);
    padding: var(--space-1) var(--space-4);
    font-size: var(--fs-1);
    color: var(--text-2);
  }
  .scale {
    flex-wrap: nowrap;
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
  .legend button::before {
    content: '';
    flex-shrink: 0;
    width: 6px;
    height: 6px;
    border: 1px solid currentColor;
  }
  .legend button[aria-pressed='true'] {
    border-color: var(--amber);
    background: var(--amber-wash);
    color: var(--text);
  }
  .legend button[aria-pressed='true']::before {
    background: currentColor;
  }
  .legend button:hover {
    color: var(--text);
  }
  .legend svg {
    fill: var(--amber);
  }
  .legend svg .line {
    fill: none;
    stroke: var(--amber);
    stroke-width: 1.5;
  }
  .note {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
  .plot-wrap {
    position: relative;
    min-height: 0;
  }
  .plot {
    position: absolute;
    inset: 0;
  }
  .hover {
    position: absolute;
    top: var(--space-2);
    left: var(--space-2);
    z-index: 4;
    display: grid;
    max-width: calc(100% - 80px);
    padding: 0 var(--space-3);
    background: var(--panel-raised);
    border: 1px solid var(--rule-strong);
    color: var(--text);
    font-size: var(--fs-2);
    pointer-events: none;
  }
  .hover .line {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    height: var(--row-h);
    white-space: nowrap;
    overflow: hidden;
  }
  .tag {
    flex-shrink: 0;
    color: var(--text-3);
    font-weight: 700;
  }
  .pop-note {
    padding: var(--space-3) var(--space-4);
    color: var(--text-2);
  }
  .plot:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
</style>
