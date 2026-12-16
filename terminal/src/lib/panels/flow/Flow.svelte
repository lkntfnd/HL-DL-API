<script lang="ts">
  import { untrack } from 'svelte';
  import { useResource } from '../../data/resource.svelte';
  import { theme } from '../../theme/theme.svelte';
  import { signedPercent, signedUsd, usd, utcDateTime } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { PanelProps } from '../define';
  import { resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import { fit } from '../../ui/fit';
  import { CURSOR_KEYS } from '../_market/cursor';
  import Segmented from '../_market/Segmented.svelte';
  import {
    buyShare,
    coinFlow,
    FLOW_WINDOWS,
    flowPoints,
    type FlowPoint,
    type FlowWindow,
  } from './cvd';
  import type { FlowSettings } from './def';
  import { FlowChart } from './flow-chart';

  let { panel, symbol, focused }: PanelProps<'FLOW', FlowSettings> = $props();

  const WINDOW_OPTIONS = FLOW_WINDOWS.map((value) => ({ value, label: value }));

  const flowWindow = $derived<FlowWindow>(
    (FLOW_WINDOWS as readonly string[]).includes(panel.settings.window)
      ? panel.settings.window
      : '1h',
  );

  const cvd = useResource(
    () =>
      symbol === null
        ? null
        : { endpoint: '/api/cvd/{coin}', path: { coin: symbol }, query: { window: flowWindow } },
    { everyMs: 10_000 },
  );
  const imbalance = useResource(
    () =>
      symbol === null
        ? null
        : { endpoint: '/api/imbalance/{file}', path: { file: `${flowWindow}.json` as const } },
    { everyMs: 10_000 },
  );

  const points = $derived(cvd.data ? flowPoints(cvd.data.points) : []);
  const flow = $derived(symbol ? coinFlow(imbalance.data, symbol) : null);
  const share = $derived(flow ? buyShare(flow) : null);

  let chart = $state.raw<FlowChart | null>(null);
  let hover = $state.raw<FlowPoint | null>(null);

  function mount(el: HTMLElement) {
    const instance = new FlowChart(el, (p) => (hover = p));
    chart = instance;
    return () => {
      instance.destroy();
      if (chart === instance) chart = null;
      hover = null;
    };
  }

  $effect(() => chart?.setPoints(points));
  $effect(() => {
    if (theme.revision > 0) untrack(() => chart)?.retheme();
  });

  const body = $derived.by((): BodyState => {
    if (symbol === null) return { kind: 'no-symbol' };
    if (cvd.data && points.length === 0) {
      return {
        kind: 'warming',
        message: `No ${symbol} trades in the last ${flowWindow} yet. CVD builds per minute from the live trade tape, so it fills as the server runs.`,
      };
    }
    return resourceState(cvd, {
      what: `${symbol} order flow`,
      isEmpty: () => false,
      empty: '',
    });
  });

  const valueText = $derived(
    hover
      ? `${utcDateTime(hover.time * 1000)} UTC, delta ${signedUsd(hover.delta)}, CVD ${signedUsd(hover.cvd)}`
      : 'No minute selected',
  );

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

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={cvd.lastUpdated}
  stale={cvd.stale}
>
  {#snippet controls()}
    <Segmented
      label="Flow window"
      value={flowWindow}
      options={WINDOW_OPTIONS}
      onchange={(v) => workspaces.updateSettings(panel.id, { window: v })}
      fit={2}
    />
  {/snippet}
  {#snippet children()}
    <div class="layout">
      <div class="readout" {@attach fit}>
        {#if hover}
          <span class="when">{utcDateTime(hover.time * 1000).slice(5, 16)}</span>
          <span><b>DELTA</b>{signedUsd(hover.delta)}</span>
          <span><b>CVD</b>{signedUsd(hover.cvd)}</span>
        {:else if flow}
          <span><b>BUY</b>{usd(flow.buy_usd)}</span>
          <span><b>SELL</b>{usd(flow.sell_usd)}</span>
          <span><b>NET</b>{signedUsd(flow.net_usd)}</span>
          <span data-fit="3"><b>IMB</b>{signedPercent(flow.imbalance * 100, 1)}</span>
          {#if share !== null}
            <span
              class="split"
              data-fit="2"
              role="img"
              aria-label="Buys {Math.round(share * 100)} percent, sells {Math.round(
                (1 - share) * 100,
              )} percent"
            >
              <i class="buy" style:flex-grow={share}></i>
              <i class="sell" style:flex-grow={1 - share}></i>
            </span>
          {/if}
        {:else}
          <span class="dim">No {flowWindow} flow summary for {symbol} yet.</span>
        {/if}
        <span class="dim key" data-fit="1">LINE CVD · BARS NET PER MINUTE</span>
      </div>
      <div
        class="plot"
        role="slider"
        tabindex="0"
        aria-label="{symbol} cumulative volume delta over {flowWindow}. Left and Right step through minutes, Home and End jump, Escape clears."
        aria-valuemin={0}
        aria-valuemax={Math.max(0, points.length - 1)}
        aria-valuenow={hover
          ? Math.max(
              0,
              points.findIndex((p) => p.time === hover?.time),
            )
          : 0}
        aria-valuetext={valueText}
        onkeydown={onPlotKey}
        onblur={() => chart?.clearCursor()}
        {@attach mount}
      ></div>
    </div>
  {/snippet}
</PanelFrame>

<style>
  .layout {
    container-type: inline-size;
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
  .dim {
    color: var(--text-3);
  }
  .key {
    flex: none;
    margin-left: auto;
    font-size: var(--fs-1);
  }
  .split {
    display: inline-flex;
    gap: 2px;
    width: 8rem;
    height: 8px;
  }
  .split i {
    flex-basis: 0;
  }
  .buy {
    background: var(--up);
  }
  .sell {
    background: var(--down);
  }
  .plot {
    position: relative;
    min-height: 0;
  }
  .plot:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
</style>
