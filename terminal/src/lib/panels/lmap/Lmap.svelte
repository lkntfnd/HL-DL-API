<script lang="ts">
  import { useResource } from '../../data/resource.svelte';
  import { price, usd } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { PanelProps } from '../define';
  import { resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import { buildLadder, levelsQuery, type Band } from '../_market/bands';
  import { readPalette, type Palette } from '../_market/palette';
  import Segmented from '../_market/Segmented.svelte';
  import type { LmapSettings } from './def';
  import { axisWidthFor, drawLadder, geometry } from './draw';
  import { indexAtY } from './scale';

  let { panel, symbol, focused }: PanelProps<'LMAP', LmapSettings> = $props();

  const RANGES = ['5', '10', '15', '25', '50'] as const;
  const RANGE_OPTIONS = RANGES.map((value) => ({ value, label: `±${value}%` }));

  const settings = $derived(panel.settings);
  const query = $derived(levelsQuery(settings.bandPct, settings.rangePct));

  const levels = useResource(
    () =>
      symbol === null
        ? null
        : { endpoint: '/api/liquidation_levels/{coin}', path: { coin: symbol }, query },
    { everyMs: 5_000 },
  );

  const ladder = $derived(
    levels.data
      ? buildLadder(
          levels.data.mark_px,
          levels.data.band_pct,
          levels.data.range_pct,
          levels.data.levels,
        )
      : null,
  );

  let active = $state(-1);
  let size = $state({ width: 0, height: 0 });
  let canvas = $state<HTMLCanvasElement>();
  let palette: Palette | null = null;
  let font = 'monospace';

  const activeBand = $derived<Band | null>(ladder?.bands[active] ?? null);

  $effect(() => {
    if (ladder && active >= ladder.bands.length) active = ladder.bands.length - 1;
  });

  function observe(el: HTMLElement) {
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

  function layout(ctx: CanvasRenderingContext2D) {
    if (!ladder) return null;
    return geometry(size.width, size.height, axisWidthFor(ctx, ladder, font));
  }

  $effect(() => {
    const el = canvas;
    const l = ladder;
    const { width, height } = size;
    const index = active;
    if (!el || !l || !palette || width === 0 || height === 0) return;
    const dpr = window.devicePixelRatio || 1;
    el.width = Math.round(width * dpr);
    el.height = Math.round(height * dpr);
    const ctx = el.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const g = layout(ctx);
    if (g) drawLadder(ctx, l, g, palette, font, index);
  });

  function onpointermove(e: PointerEvent) {
    const ctx = canvas?.getContext('2d');
    const g = ctx ? layout(ctx) : null;
    if (!g || !ladder) return;
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const x = e.clientX - rect.left;
    active =
      x < g.left || x > g.right ? -1 : indexAtY(e.clientY - rect.top, ladder.bands.length, g.plot);
  }

  function onkeydown(e: KeyboardEvent) {
    if (!ladder || ladder.bands.length === 0) return;
    const n = ladder.bands.length;
    const from = active >= 0 ? active : bandNearMark();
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

  function bandNearMark(): number {
    if (!ladder) return 0;
    const i = ladder.bands.findIndex((b) => b.high > ladder!.mark);
    return i < 0 ? ladder.bands.length - 1 : i;
  }

  function describe(b: Band): string {
    const side =
      b.side === 'below'
        ? `${usd(b.cum)} of longs liquidate between the mark and here`
        : `${usd(b.cum)} of shorts liquidate between the mark and here`;
    return `${price(b.low)} to ${price(b.high)}: longs ${usd(b.longUsd)}, shorts ${usd(b.shortUsd)}, ${b.positions} positions. ${side}.`;
  }

  const body = $derived.by((): BodyState => {
    if (symbol === null) return { kind: 'no-symbol' };
    if (!levels.data && levels.error?.code === 'no_price') {
      return {
        kind: 'warming',
        message: `The server holds no price for ${symbol} yet. The map appears once the first mid arrives.`,
      };
    }
    return resourceState(levels, {
      what: `${symbol} liquidation levels`,
      isEmpty: (d) => d.positions === 0,
      empty: `No tracked ${symbol} position has a liquidation price within ±${query.range_pct}% of the mark. Tracked whale positions fill in as the server polls them.`,
    });
  });

  const nonEmpty = $derived(
    (ladder?.bands ?? []).filter((b) => b.longUsd > 0 || b.shortUsd > 0).reverse(),
  );
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={levels.lastUpdated}
  stale={levels.stale}
>
  {#snippet controls()}
    <Segmented
      label="Price range"
      value={String(query.range_pct)}
      options={RANGE_OPTIONS}
      onchange={(v) => workspaces.updateSettings(panel.id, { rangePct: Number(v) })}
      fit={2}
    />
  {/snippet}
  {#snippet children()}
    {#if ladder && levels.data}
      <div class="layout">
        <div class="readout">
          {#if activeBand}
            <span class="range">{price(activeBand.low)}–{price(activeBand.high)}</span>
            <span><b>LONG</b>{usd(activeBand.longUsd)}</span>
            <span><b>SHORT</b>{usd(activeBand.shortUsd)}</span>
            <span>
              <b>{activeBand.side === 'below' ? 'LONGS TO HERE' : 'SHORTS TO HERE'}</b>{usd(
                activeBand.cum,
              )}
            </span>
            <span><b>POS</b>{activeBand.positions}</span>
          {:else}
            <span><b>MARK</b>{price(ladder.mark)}</span>
            <span><b>LONG</b>{usd(levels.data.total_long_usd)}</span>
            <span><b>SHORT</b>{usd(levels.data.total_short_usd)}</span>
            <span><b>POS</b>{levels.data.positions}</span>
            <span class="dim">BAND {ladder.bandPct}% ±{ladder.rangePct}%</span>
          {/if}
        </div>
        <div
          class="plot"
          role="slider"
          tabindex="0"
          aria-label="Liquidation bands for {symbol}. Up and Down step through bands, Page Up and Page Down jump ten."
          aria-valuemin={0}
          aria-valuemax={Math.max(0, ladder.bands.length - 1)}
          aria-valuenow={active >= 0 ? active : bandNearMark()}
          aria-valuetext={activeBand ? describe(activeBand) : `Mark ${price(ladder.mark)}`}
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
            Bands with tracked liquidations, highest price first. Mark {price(ladder.mark)}.
          </caption>
          <thead>
            <tr>
              <th scope="col">Price from</th>
              <th scope="col">Price to</th>
              <th scope="col">Longs USD</th>
              <th scope="col">Shorts USD</th>
              <th scope="col">Cumulative from mark USD</th>
            </tr>
          </thead>
          <tbody>
            {#each nonEmpty as band (band.low)}
              <tr>
                <td>{price(band.low)}</td>
                <td>{price(band.high)}</td>
                <td>{usd(band.longUsd)}</td>
                <td>{usd(band.shortUsd)}</td>
                <td>{usd(band.cum)}</td>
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
    grid-template-rows: var(--bar-h) minmax(0, 1fr);
    height: 100%;
    min-height: 10rem;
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
  .readout b {
    margin-right: var(--space-2);
    color: var(--text-3);
    font-weight: 400;
  }
  .range {
    color: var(--amber);
  }
  .dim {
    margin-left: auto;
    color: var(--text-3);
  }
  .plot {
    position: relative;
    min-height: 0;
    cursor: crosshair;
  }
  .plot:focus-visible {
    outline: 1px solid var(--amber);
    outline-offset: -1px;
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
</style>
