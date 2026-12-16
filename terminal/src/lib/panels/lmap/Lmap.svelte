<script lang="ts">
  import { untrack } from 'svelte';
  import { openWallet } from '../../command/open-wallet';
  import { useResource } from '../../data/resource.svelte';
  import { price, usd } from '../../format';
  import { theme } from '../../theme/theme.svelte';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { PanelProps } from '../define';
  import { resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import BandPositions from '../_market/BandPositions.svelte';
  import BandReadout from '../_market/BandReadout.svelte';
  import { buildLadder, describeBand, levelsQuery, type Band } from '../_market/bands';
  import Popover from '../_market/Popover.svelte';
  import { EMPTY_BAND, Notice } from '../_market/notice.svelte';
  import NoticeLine from '../_market/NoticeLine.svelte';
  import { readPalette, type Palette } from '../_market/palette';
  import Segmented from '../_market/Segmented.svelte';
  import type { LmapSettings } from './def';
  import { axisWidthFor, drawLadder, geometry } from './draw';
  import { indexAtY, rowSpan } from './scale';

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
  let plotEl = $state<HTMLElement>();
  let palette = $state.raw<Palette | null>(null);
  let font = 'monospace';
  let pop = $state.raw<{ band: Band; coin: string; x: number; y: number } | null>(null);

  const activeBand = $derived<Band | null>(ladder?.bands[active] ?? null);

  $effect(() => {
    if (ladder && active >= ladder.bands.length) active = ladder.bands.length - 1;
  });

  $effect(() => {
    if (theme.revision === 0) return;
    const el = untrack(() => plotEl);
    if (el) palette = readPalette(el);
  });

  const notice = new Notice();
  $effect(() => () => notice.clear());

  $effect(() => {
    void symbol;
    pop = null;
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

  function bandIndexAt(e: MouseEvent): number {
    const ctx = canvas?.getContext('2d');
    const g = ctx ? layout(ctx) : null;
    if (!g || !ladder) return -1;
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const x = e.clientX - rect.left;
    return x < g.left || x > g.right
      ? -1
      : indexAtY(e.clientY - rect.top, ladder.bands.length, g.plot);
  }

  function onpointermove(e: PointerEvent) {
    const next = bandIndexAt(e);
    if (next !== active) notice.clear();
    active = next;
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
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (active < 0) active = bandNearMark();
      openActive();
    } else if (e.key === 'Escape') {
      active = -1;
    }
  }

  function openBand(index: number, x: number, y: number) {
    const band = ladder?.bands[index];
    if (!band || symbol === null) return;
    if (band.positions === 0) {
      notice.show(EMPTY_BAND);
      return;
    }
    notice.clear();
    pop = { band, coin: symbol, x, y };
  }

  // A tap fires no pointermove first, so the band comes from the click point.
  function onclick(e: MouseEvent) {
    active = bandIndexAt(e);
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    openBand(active, e.clientX - rect.left, e.clientY - rect.top);
  }

  function openActive() {
    const ctx = canvas?.getContext('2d');
    const g = ctx ? layout(ctx) : null;
    if (!g || !ladder || active < 0) return;
    const { y, h } = rowSpan(active, ladder.bands.length, g.plot);
    openBand(active, g.center, y + h / 2);
  }

  function openWalletFromPopover(address: string) {
    pop = null;
    openWallet(address, panel.id);
  }

  function bandNearMark(): number {
    if (!ladder) return 0;
    const i = ladder.bands.findIndex((b) => b.high > ladder!.mark);
    return i < 0 ? ladder.bands.length - 1 : i;
  }

  const describe = (b: Band) => describeBand(b, { price, usd });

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
            <BandReadout band={activeBand} />
          {:else}
            <span><b>MARK</b>{price(ladder.mark)}</span>
            <span><b>LONG</b>{usd(levels.data.total_long_usd)}</span>
            <span><b>SHORT</b>{usd(levels.data.total_short_usd)}</span>
            <span><b>POS</b>{levels.data.positions}</span>
            <span class="dim">BAND {ladder.bandPct}% ±{ladder.rangePct}%</span>
          {/if}
        </div>
        <div class="plot-wrap">
          <!-- svelte-ignore a11y_click_events_have_key_events (Enter on the slider opens the same list) -->
          <div
            class="plot"
            class:clickable={(activeBand?.positions ?? 0) > 0}
            role="slider"
            tabindex="0"
            aria-label="Liquidation bands for {symbol}. Up and Down step through bands, Page Up and Page Down jump ten, Enter lists the tracked positions in the band."
            aria-valuemin={0}
            aria-valuemax={Math.max(0, ladder.bands.length - 1)}
            aria-valuenow={active >= 0 ? active : bandNearMark()}
            aria-valuetext={activeBand ? describe(activeBand) : `Mark ${price(ladder.mark)}`}
            {onkeydown}
            {onpointermove}
            {onclick}
            onpointerleave={() => {
              if (!pop) active = -1;
            }}
            onblur={(e) => {
              if (!(
                e.relatedTarget instanceof Node &&
                e.currentTarget.parentElement?.contains(e.relatedTarget)
              ))
                active = -1;
            }}
            {@attach observe}
          >
            <canvas bind:this={canvas} aria-hidden="true"></canvas>
          </div>
          <NoticeLine {notice} />
          {#if pop}
            <Popover
              x={pop.x}
              y={pop.y}
              title="{pop.coin} positions liquidating at {price(pop.band.low)}–{price(
                pop.band.high,
              )}"
              returnTo={plotEl ?? null}
              onclose={() => (pop = null)}
            >
              <BandPositions coin={pop.coin} band={pop.band} onopen={openWalletFromPopover} />
            </Popover>
          {/if}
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
  .dim {
    margin-left: auto;
    color: var(--text-3);
  }
  .plot-wrap {
    position: relative;
    min-height: 0;
  }
  .plot {
    position: absolute;
    inset: 0;
    cursor: crosshair;
  }
  .plot.clickable {
    cursor: pointer;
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
