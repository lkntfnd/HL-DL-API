<script lang="ts">
  import { useResource } from '../../data/resource.svelte';
  import { direction, price, signedPercent, signedUsd, usd } from '../../format';
  import type { components } from '../../api/schema';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { ChartPane } from '../_derivs/chart';
  import Grid from '../_derivs/Grid.svelte';
  import type { GridColumn } from '../_derivs/grid';
  import Seg from '../_derivs/Seg.svelte';
  import { nextSort } from '../_derivs/sort';
  import TimeChart from '../_derivs/TimeChart.svelte';
  import type { PanelProps } from '../define';
  import { errorMessage, resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import { OI_HOURS, OI_WINDOWS, type OiSettings, type OiSortKey } from './def';
  import { rangeChange, sortChanges } from './series';

  type OiChange = components['schemas']['OiChange'];

  let { panel, symbol, focused }: PanelProps<'OI', OiSettings> = $props();
  const settings = $derived(panel.settings);

  let marketPick = $state(false);
  const market = $derived(symbol === null || marketPick);

  const series = useResource(
    () =>
      market || symbol === null
        ? null
        : {
            endpoint: '/api/open_interest/{coin}',
            path: { coin: symbol },
            query: { hours: settings.hours },
          },
    { everyMs: 60_000 },
  );
  const changes = useResource(
    () =>
      market
        ? { endpoint: '/api/open_interest/changes.json', query: { window: settings.window } }
        : null,
    { everyMs: 30_000 },
  );

  const points = $derived(series.data?.points ?? []);
  const change = $derived(rangeChange(points));
  const rows = $derived(sortChanges(changes.data?.data ?? [], settings.sortKey, settings.sortDir));

  const body = $derived.by((): BodyState => {
    if (market) {
      const state = resourceState(changes, {
        what: `open interest changes over ${settings.window}`,
        isEmpty: (d) => d.data.length === 0,
        empty: '',
      });
      return state.kind === 'empty'
        ? {
            kind: 'warming',
            message: `Changes over ${settings.window} compare against a sample at least ${settings.window} old. They appear once the server has been up that long; pick a shorter window meanwhile.`,
          }
        : state;
    }
    if (series.data === null) {
      return series.error
        ? {
            kind: 'error',
            message: errorMessage(series.error),
            retry: () => series.refresh(),
          }
        : { kind: 'loading', what: `${symbol} open interest` };
    }
    if (points.length < 2) {
      return {
        kind: 'warming',
        message: `Open interest for ${symbol} is sampled once a minute. The chart fills as the server runs and keeps 48 hours.`,
      };
    }
    return { kind: 'ready' };
  });

  const view = $derived(market ? changes : series);

  const panes = $derived<ChartPane[]>([
    {
      id: 'oi',
      name: 'OI USD',
      kind: 'line',
      points: points.map((p) => ({ time: p.time, value: p.open_interest_usd })),
      format: usd,
      weight: 2,
    },
    {
      id: 'mark',
      name: 'MARK',
      kind: 'line',
      points: points.map((p) => ({ time: p.time, value: p.mark_px })),
      format: price,
      weight: 1,
    },
  ]);

  const columns: GridColumn[] = [
    { key: 'coin', label: 'COIN', width: '12ch', sortable: true, rowHeader: true },
    { key: 'to', label: 'OI NOW', width: '10ch', numeric: true, sortable: true },
    {
      key: 'abs',
      label: 'Δ USD',
      width: '11ch',
      numeric: true,
      sortable: true,
      title: 'Sorted by size of the change',
    },
    { key: 'pct', label: 'Δ %', width: '10ch', numeric: true, sortable: true },
    { key: 'price', label: 'PX Δ %', width: '10ch', numeric: true, sortable: true },
  ];

  function onsort(key: string) {
    const next = nextSort({ key: settings.sortKey, dir: settings.sortDir }, key as OiSortKey, [
      'coin',
    ]);
    workspaces.updateSettings(panel.id, { sortKey: next.key, sortDir: next.dir });
  }

  function pick(row: OiChange) {
    marketPick = false;
    workspaces.setSymbol(row.coin, panel.id);
  }
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={view.lastUpdated}
  stale={view.stale}
>
  {#snippet controls()}
    <Seg
      label="View"
      value={market ? 'market' : 'coin'}
      options={[
        { value: 'coin', label: symbol ?? 'COIN', disabled: symbol === null },
        { value: 'market', label: 'ALL', title: 'Open interest change of every coin' },
      ]}
      onchange={(v) => (marketPick = v === 'market')}
      fit={3}
    />
    {#if market}
      <Seg
        label="Change window"
        value={settings.window}
        options={OI_WINDOWS.map((w) => ({ value: w, label: w.toUpperCase() }))}
        onchange={(window) => workspaces.updateSettings(panel.id, { window })}
        fit={2}
      />
    {:else}
      <Seg
        label="History"
        value={settings.hours}
        options={OI_HOURS.map((h) => ({ value: h, label: `${h}H` }))}
        onchange={(hours) => workspaces.updateSettings(panel.id, { hours })}
        fit={2}
      />
    {/if}
  {/snippet}
  {#snippet children()}
    {#if market}
      <Grid
        caption="Open interest change over {settings.window} by coin. Enter on a row opens that coin's open interest history."
        {columns}
        {rows}
        keyOf={(r: OiChange) => r.coin}
        sort={{ key: settings.sortKey, dir: settings.sortDir }}
        {onsort}
        current={symbol}
        onactivate={pick}
      >
        {#snippet cell(row: OiChange, column: GridColumn)}
          {#if column.key === 'coin'}
            {row.coin}
          {:else if column.key === 'to'}
            {usd(row.to_usd)}
          {:else if column.key === 'abs'}
            <span class={direction(row.change_usd)}>{signedUsd(row.change_usd)}</span>
          {:else if column.key === 'pct'}
            <span class={direction(row.change_pct)}>{signedPercent(row.change_pct)}</span>
          {:else}
            <span class={direction(row.price_change_pct)}>
              {signedPercent(row.price_change_pct)}
            </span>
          {/if}
        {/snippet}
      </Grid>
    {:else}
      <div class="coin">
        {#if change}
          <p class="summary">
            <span>OI {usd(change.toUsd)}</span>
            <span>
              {settings.hours}H
              <span class={direction(change.changeUsd)}>{signedUsd(change.changeUsd)}</span>
              <span class={direction(change.changePct)}>{signedPercent(change.changePct)}</span>
            </span>
            <span>
              PRICE
              <span class={direction(change.priceChangePct)}>
                {signedPercent(change.priceChangePct)}
              </span>
            </span>
          </p>
        {/if}
        <div class="plot">
          <TimeChart
            {panes}
            label="{symbol} open interest in USD with mark price below, one sample a minute over {settings.hours} hours."
          />
        </div>
      </div>
    {/if}
  {/snippet}
</PanelFrame>

<style>
  .coin {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .summary {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-6);
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--rule);
    color: var(--text-2);
  }
  .plot {
    flex: 1 1 auto;
    min-height: 10rem;
  }
</style>
