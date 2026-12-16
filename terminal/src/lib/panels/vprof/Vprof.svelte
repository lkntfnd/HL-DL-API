<script lang="ts">
  import { untrack } from 'svelte';
  import { useResource } from '../../data/resource.svelte';
  import { price, signedUsd, usd } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import { theme } from '../../theme/theme.svelte';
  import { fit } from '../../ui/fit';
  import type { PanelProps } from '../define';
  import { resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import BucketReadout from '../_market/BucketReadout.svelte';
  import { readPalette, type Palette } from '../_market/palette';
  import {
    bucketIndexAt,
    bucketReadout,
    describeBucket,
    parseProfile,
    PROFILE_WINDOWS,
    profileStats,
    rowTotal,
    type ProfileWindow,
  } from '../_market/profile';
  import Segmented from '../_market/Segmented.svelte';
  import { indexAtY } from '../lmap/scale';
  import '../toolbar.css';
  import type { VprofSettings } from './def';
  import { drawProfile, geometry } from './draw';

  let { panel, symbol, focused }: PanelProps<'VPROF', VprofSettings> = $props();

  const WINDOW_OPTIONS = PROFILE_WINDOWS.map((value) => ({ value, label: value }));
  const COUNTS = ['25', '50', '100', '200'] as const;
  const COUNT_OPTIONS = COUNTS.map((value) => ({ value, label: value }));

  const settings = $derived(panel.settings);
  const span = $derived<ProfileWindow>(
    PROFILE_WINDOWS.includes(settings.window) ? settings.window : '1h',
  );
  const buckets = $derived(Math.min(200, Math.max(10, Math.round(Number(settings.buckets) || 50))));

  const profile = useResource(
    () =>
      symbol === null
        ? null
        : {
            endpoint: '/api/volume_profile/{coin}',
            path: { coin: symbol },
            query: { buckets, window: span },
          },
    { everyMs: 10_000, parse: parseProfile },
  );

  const data = $derived(profile.data);
  const stats = $derived(data ? profileStats(data.rows) : null);
  const buyTotal = $derived(data ? data.rows.reduce((sum, r) => sum + r.buyUsd, 0) : 0);

  let active = $state(-1);
  let size = $state({ width: 0, height: 0 });
  let canvas = $state<HTMLCanvasElement>();
  let plotEl = $state<HTMLElement>();
  let palette = $state.raw<Palette | null>(null);
  let font = 'monospace';

  const activeBucket = $derived(data && stats ? bucketReadout(data, active, stats.total) : null);
  const fmt = { price, usd };

  $effect(() => {
    if (data && active >= data.rows.length) active = data.rows.length - 1;
  });

  $effect(() => {
    if (theme.revision === 0) return;
    const el = untrack(() => plotEl);
    if (el) palette = readPalette(el);
  });

  function observe(el: HTMLElement) {
    plotEl = el;
    palette = readPalette(el);
    font = getComputedStyle(el).getPropertyValue('--font-mono').trim() || 'monospace';
    const ro = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const { width, height } = entry.contentRect;
      size = { width: Math.floor(width), height: Math.floor(height) };
    });
    ro.observe(el);
    return () => ro.disconnect();
  }

  $effect(() => {
    const el = canvas;
    const d = data;
    const s = stats;
    const p = palette;
    const { width, height } = size;
    const index = active;
    if (!el || !d || !s || !p || width === 0 || height === 0) return;
    const dpr = window.devicePixelRatio || 1;
    el.width = Math.round(width * dpr);
    el.height = Math.round(height * dpr);
    const ctx = el.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const g = geometry(ctx, d, width, height, font);
    if (g) drawProfile(ctx, d, s, g, p, font, index);
  });

  function onpointermove(e: PointerEvent) {
    const ctx = canvas?.getContext('2d');
    if (!ctx || !data) return;
    const g = geometry(ctx, data, size.width, size.height, font);
    if (!g) return;
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const x = e.clientX - rect.left;
    const slot = indexAtY(e.clientY - rect.top, g.slots, g.plot);
    active =
      x < g.left || x > g.right || slot < 0
        ? -1
        : bucketIndexAt(data, g.low + (slot + 0.5) * data.bucketSize);
  }

  function pocIndex(): number {
    return stats && stats.poc >= 0 ? stats.poc : 0;
  }

  function onkeydown(e: KeyboardEvent) {
    if (!data || data.rows.length === 0) return;
    const n = data.rows.length;
    const from = active >= 0 ? active : pocIndex();
    const moves: Record<string, number> = {
      ArrowUp: from + 1,
      ArrowDown: from - 1,
      PageUp: from + 10,
      PageDown: from - 10,
      Home: n - 1,
      End: 0,
    };
    const target = moves[e.key];
    if (target !== undefined) {
      e.preventDefault();
      active = Math.min(n - 1, Math.max(0, target));
    } else if (e.key === 'Escape') {
      active = -1;
    }
  }

  const body = $derived.by((): BodyState => {
    if (symbol === null) return { kind: 'no-symbol' };
    if (data && stats && stats.total === 0) {
      return {
        kind: 'warming',
        message: `No ${symbol} trades in the last ${span} yet. Buckets fill from the live Hyperliquid trade tape while the server runs.`,
      };
    }
    return resourceState(profile, {
      what: `${symbol} price buckets`,
      isEmpty: (d) => d.rows.length === 0,
      empty: `No ${symbol} trades in the last ${span}.`,
    });
  });

  function save(patch: Partial<VprofSettings>) {
    workspaces.updateSettings(panel.id, patch);
  }

  const poc = $derived(data && stats ? data.rows[stats.poc] : undefined);
  const vaLow = $derived(data && stats ? data.rows[stats.vaLow] : undefined);
  const vaHigh = $derived(data && stats ? data.rows[stats.vaHigh] : undefined);
  const nonEmpty = $derived((data?.rows ?? []).filter((r) => rowTotal(r) > 0).reverse());
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={profile.lastUpdated}
  stale={profile.stale}
>
  {#snippet controls()}
    <Segmented
      label="Window"
      value={span}
      options={WINDOW_OPTIONS}
      onchange={(v) => save({ window: v })}
      fit={2}
    />
  {/snippet}
  {#snippet children()}
    {#if data && stats}
      <div class="layout">
        <div class="ptoolbar" {@attach fit}>
          <span class="legend" data-fit="3">
            <i class="buy" aria-hidden="true"></i>BUY
            <svg class="sell" viewBox="0 0 10 8" width="10" height="8" aria-hidden="true">
              <rect width="10" height="8" />
              <path d="M-1 3l4-4M1 9l8-8M7 9l4-4" />
            </svg>SELL
            <i class="va" aria-hidden="true"></i>VALUE AREA 70%
          </span>
          <span class="buckets" data-fit="4">
            <span aria-hidden="true">Buckets</span>
            <Segmented
              label="Price buckets"
              value={String(buckets)}
              options={COUNT_OPTIONS}
              onchange={(v) => save({ buckets: Number(v) })}
            />
          </span>
          <span class="count">{usd(data.bucketSize)} per bucket</span>
        </div>
        <div class="readout" {@attach fit}>
          {#if activeBucket}
            <BucketReadout bucket={activeBucket} fit />
          {:else}
            <span><b>POC</b>{price(poc?.price)}</span>
            <span>
              <b>VA</b>{price(vaLow?.price)}–{price(vaHigh ? vaHigh.price + data.bucketSize : null)}
            </span>
            <span data-fit="2"><b>TOTAL</b>{usd(stats.total)}</span>
            <span data-fit="1">
              <b>NET</b>{signedUsd(buyTotal - (stats.total - buyTotal))}
            </span>
          {/if}
        </div>
        <div
          class="plot"
          role="slider"
          tabindex="0"
          aria-label="Price buckets for {symbol} over {span}. Up and Down step through buckets, Page Up and Page Down jump ten."
          aria-valuemin={0}
          aria-valuemax={Math.max(0, data.rows.length - 1)}
          aria-valuenow={active >= 0 ? active : pocIndex()}
          aria-valuetext={activeBucket
            ? describeBucket(activeBucket, fmt)
            : `Point of control ${price(poc?.price)}, value area ${price(vaLow?.price)} to ${price(vaHigh ? vaHigh.price + data.bucketSize : null)}`}
          {onkeydown}
          {onpointermove}
          onpointerleave={() => (active = -1)}
          onblur={() => (active = -1)}
          {@attach observe}
        >
          <canvas bind:this={canvas} aria-hidden="true"></canvas>
        </div>
        <table class="visually-hidden">
          <caption>
            {symbol} traded USD per price bucket over {span}, highest price first.
          </caption>
          <thead>
            <tr>
              <th scope="col">Price from</th>
              <th scope="col">Bought USD</th>
              <th scope="col">Sold USD</th>
              <th scope="col">Net USD</th>
            </tr>
          </thead>
          <tbody>
            {#each nonEmpty as row (row.price)}
              <tr>
                <td>{price(row.price)}</td>
                <td>{usd(row.buyUsd)}</td>
                <td>{usd(row.sellUsd)}</td>
                <td>{signedUsd(row.buyUsd - row.sellUsd)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  {/snippet}
</PanelFrame>

<style>
  .layout {
    display: grid;
    grid-template-rows: var(--bar-h) var(--bar-h) minmax(0, 1fr);
    height: 100%;
    min-height: 10rem;
  }
  .legend {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }
  .legend i {
    display: inline-block;
    width: 10px;
    height: 8px;
  }
  .legend > :not(:first-child) {
    margin-left: var(--space-4);
  }
  .legend .buy {
    background: var(--up);
  }
  .legend .sell rect {
    fill: var(--down);
  }
  .legend .sell path {
    stroke: var(--panel);
    stroke-width: 1.5;
  }
  .buckets {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .legend .va {
    width: 3px;
    height: 10px;
    background: var(--text-3);
  }
  .readout {
    display: flex;
    align-items: center;
    gap: var(--space-5);
    padding: 0 var(--space-4);
    border-bottom: 1px solid var(--rule);
    white-space: nowrap;
    overflow: hidden;
  }
  .readout > span {
    flex-shrink: 0;
  }
  .readout b {
    margin-right: var(--space-2);
    color: var(--text-3);
    font-weight: 400;
  }
  .plot {
    position: relative;
    min-height: 0;
    cursor: crosshair;
  }
  .plot:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
</style>
