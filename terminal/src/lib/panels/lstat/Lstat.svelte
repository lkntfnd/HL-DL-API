<script lang="ts">
  import { useResource } from '../../data/resource.svelte';
  import { usd } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import Grid from '../_derivs/Grid.svelte';
  import type { GridColumn } from '../_derivs/grid';
  import { sequentialStep, share } from '../_derivs/scale';
  import Seg from '../_derivs/Seg.svelte';
  import Shade from '../_derivs/Shade.svelte';
  import { nextSort, sortBy, type SortState } from '../_derivs/sort';
  import type { PanelProps } from '../define';
  import { resourceState, type BodyState } from '../frame';
  import { VENUES, type Venue } from '../liq/def';
  import PanelFrame from '../PanelFrame.svelte';
  import type { LstatSettings } from './def';
  import Imbalance from './Imbalance.svelte';
  import { measureOf, SHARE_STEPS, windowRows, type CoinTotals, type WindowRow } from './stats';

  let { panel, symbol, focused }: PanelProps<'LSTAT', LstatSettings> = $props();
  const settings = $derived(panel.settings);

  const stats = useResource(() => ({ endpoint: '/api/all_liquidations/stats.json' }), {
    everyMs: 15_000,
  });

  const rows = $derived(stats.data ? windowRows(stats.data) : []);
  const selected = $derived(rows.find((r) => r.window === settings.window) ?? null);

  const body = $derived<BodyState>(
    resourceState(stats, {
      what: 'liquidation totals',
      isEmpty: (d) => d.windows['7d'].count === 0,
      empty:
        'No liquidation has been recorded on any venue since the server started. Totals fill as liquidations print.',
    }),
  );

  const MEASURE_LABEL = { total: 'ALL', long: 'LONG', short: 'SHORT' } as const;

  const windowColumns = $derived<GridColumn[]>([
    { key: 'window', label: 'WIN', width: '6ch', rowHeader: true },
    { key: 'long', label: 'LONGS LIQ', width: '11ch', numeric: true },
    { key: 'short', label: 'SHORTS LIQ', width: '11ch', numeric: true },
    { key: 'imbalance', label: 'LONG/SHORT', width: '20ch' },
    ...VENUES.map((v) => ({
      key: v.value,
      label: `${v.short} ${MEASURE_LABEL[settings.measure]}`,
      width: '11ch',
      numeric: true,
      title: `${v.label}: ${MEASURE_LABEL[settings.measure].toLowerCase()} liquidated USD`,
    })),
  ]);

  let coinSort = $state<SortState>({ key: 'total', dir: 'desc' });
  const coinValue: Record<string, (r: CoinTotals) => number | string> = {
    coin: (r) => r.coin,
    long: (r) => r.long_usd,
    short: (r) => r.short_usd,
    total: (r) => r.total_usd,
  };
  const coins = $derived(
    selected
      ? sortBy(
          selected.top,
          coinValue[coinSort.key] ?? coinValue['total']!,
          coinSort.dir,
          (r) => r.coin,
        )
      : [],
  );
  const coinColumns: GridColumn[] = [
    { key: 'coin', label: 'COIN', width: '12ch', sortable: true, rowHeader: true },
    { key: 'long', label: 'LONGS LIQ', width: '11ch', numeric: true, sortable: true },
    { key: 'short', label: 'SHORTS LIQ', width: '11ch', numeric: true, sortable: true },
    { key: 'total', label: 'TOTAL', width: '11ch', numeric: true, sortable: true },
    { key: 'imbalance', label: 'LONG/SHORT', width: '20ch' },
  ];

  function venueStep(row: WindowRow, venue: Venue): number {
    const whole = measureOf(row.totals, settings.measure);
    return sequentialStep(
      share(measureOf(row.venues[venue], settings.measure), whole),
      SHARE_STEPS,
    );
  }

  function venueTitle(row: WindowRow, venue: Venue): string {
    const v = row.venues[venue];
    const s = share(measureOf(v, settings.measure), measureOf(row.totals, settings.measure));
    const pct = s === null ? '' : `, ${Math.round(s * 100)}% of the ${row.window} total`;
    return `${row.window}: longs ${usd(v.long_usd)} (${v.long_count}), shorts ${usd(v.short_usd)} (${v.short_count})${pct}`;
  }
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={stats.lastUpdated}
  stale={stats.stale}
>
  {#snippet controls()}
    <Seg
      label="Venue cells show"
      value={settings.measure}
      options={[
        { value: 'total', label: 'ALL' },
        { value: 'long', label: 'LONGS' },
        { value: 'short', label: 'SHORTS' },
      ]}
      onchange={(measure) => workspaces.updateSettings(panel.id, { measure })}
    />
  {/snippet}
  {#snippet children()}
    <Grid
      caption="Liquidated USD per window on all venues. Long means long positions were closed. Enter on a window lists its top coins."
      columns={windowColumns}
      {rows}
      keyOf={(r: WindowRow) => r.window}
      current={selected?.window ?? null}
      onactivate={(r: WindowRow) => workspaces.updateSettings(panel.id, { window: r.window })}
    >
      {#snippet cell(row: WindowRow, column: GridColumn)}
        {#if column.key === 'window'}
          {row.window.toUpperCase()}
        {:else if column.key === 'long'}
          {usd(row.totals.long_usd)}
        {:else if column.key === 'short'}
          {usd(row.totals.short_usd)}
        {:else if column.key === 'imbalance'}
          <Imbalance long={row.totals.long_usd} short={row.totals.short_usd} />
        {:else}
          {@const venue = column.key as Venue}
          <Shade scale="sequential" step={venueStep(row, venue)} title={venueTitle(row, venue)}>
            {usd(measureOf(row.venues[venue], settings.measure))}
          </Shade>
        {/if}
      {/snippet}
    </Grid>
    <p class="legend">
      <span>Venue share of the window:</span>
      {#each SHARE_STEPS as step, i (step)}
        <span class="key">
          <Shade scale="sequential" step={i + 1}>{Math.round(step * 100)}%+</Shade>
        </span>
      {/each}
    </p>
    {#if selected}
      <h3>TOP COINS {selected.window.toUpperCase()}</h3>
      {#if coins.length === 0}
        <p class="none">No liquidations in the last {selected.window}.</p>
      {:else}
        <Grid
          caption="Coins with the most liquidated USD in {selected.window}. Enter on a row sets the coin of this panel's link group."
          columns={coinColumns}
          rows={coins}
          keyOf={(r: CoinTotals) => r.coin}
          sort={coinSort}
          onsort={(key) => (coinSort = nextSort(coinSort, key, ['coin']))}
          current={symbol}
          onactivate={(r: CoinTotals) => workspaces.setSymbol(r.coin, panel.id)}
        >
          {#snippet cell(row: CoinTotals, column: GridColumn)}
            {#if column.key === 'coin'}
              {row.coin}
            {:else if column.key === 'long'}
              {usd(row.long_usd)}
            {:else if column.key === 'short'}
              {usd(row.short_usd)}
            {:else if column.key === 'total'}
              {usd(row.total_usd)}
            {:else}
              <Imbalance long={row.long_usd} short={row.short_usd} />
            {/if}
          {/snippet}
        </Grid>
      {/if}
    {/if}
  {/snippet}
</PanelFrame>

<style>
  .legend {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-3);
    color: var(--text-3);
    font-size: var(--fs-2);
    border-bottom: 1px solid var(--rule);
  }
  .key {
    display: inline-block;
    min-width: 6ch;
    padding: 0 var(--space-3);
    color: var(--text);
  }
  h3 {
    padding: var(--space-4) var(--space-3) var(--space-2);
    color: var(--amber);
    font-size: var(--fs-2);
    font-weight: 700;
  }
  .none {
    padding: var(--space-3);
    color: var(--text-3);
  }
</style>
