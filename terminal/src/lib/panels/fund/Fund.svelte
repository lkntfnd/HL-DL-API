<script lang="ts">
  import { useResource } from '../../data/resource.svelte';
  import { signedPercent } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { ChartPane } from '../_derivs/chart';
  import Grid from '../_derivs/Grid.svelte';
  import type { GridColumn } from '../_derivs/grid';
  import Seg from '../_derivs/Seg.svelte';
  import Shade from '../_derivs/Shade.svelte';
  import { nextSort, type SortState } from '../_derivs/sort';
  import TimeChart from '../_derivs/TimeChart.svelte';
  import type { PanelProps } from '../define';
  import { errorMessage, resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import type { FundSettings } from './def';
  import {
    buildMatrix,
    formatRate,
    fundingStep,
    historyRange,
    HL,
    inMarket,
    inUnit,
    parseHistory,
    sortMatrix,
    venueShort,
    venuesOf,
    type MatrixRow,
  } from './matrix';

  let { panel, symbol, focused }: PanelProps<'FUND', FundSettings> = $props();
  const settings = $derived(panel.settings);

  const funding = useResource(() => ({ endpoint: '/api/funding.json' }), { everyMs: 30_000 });
  const history = useResource(
    () =>
      symbol === null
        ? null
        : {
            endpoint: '/api/funding/history/{coin}',
            path: { coin: symbol },
            query: historyRange(settings.historyDays, Date.now()),
          },
    { everyMs: 300_000, parse: parseHistory },
  );

  const venues = $derived(venuesOf(funding.data?.data ?? []));
  const sort = $derived<SortState>({ key: settings.sortKey, dir: settings.sortDir });
  const rows = $derived(
    sortMatrix(
      buildMatrix(funding.data?.data ?? []).filter((r) => inMarket(r.coin, settings.market)),
      sort.key,
      sort.dir,
    ),
  );

  const unitLabel = $derived(settings.unit === 'apr' ? 'APR%' : '1H%');
  const columns = $derived<GridColumn[]>([
    { key: 'coin', label: 'COIN', width: '12ch', sortable: true, rowHeader: true },
    ...venues.map((v) => ({
      key: `v:${v}`,
      label: `${venueShort(v)} ${unitLabel}`,
      width: '12ch',
      numeric: true,
      sortable: true,
      title: v === HL ? 'Hyperliquid current funding' : `${v} predicted next funding`,
    })),
    {
      key: 'spread',
      label: `HL−CEX ${unitLabel}`,
      width: '14ch',
      numeric: true,
      sortable: true,
      title: 'Hyperliquid minus the venue that differs most. Sorted by size.',
    },
    { key: 'vs', label: 'VS', width: '6ch' },
  ]);

  const body = $derived<BodyState>(
    resourceState(funding, {
      what: 'funding rates',
      isEmpty: () => rows.length === 0,
      empty: 'The server has no market contexts yet. Funding fills within a minute of startup.',
    }),
  );

  function save(patch: Partial<FundSettings>) {
    workspaces.updateSettings(panel.id, patch);
  }

  function onsort(key: string) {
    const next = nextSort(sort, key, ['coin']);
    save({ sortKey: next.key, sortDir: next.dir });
  }

  const SORT_MODES = [
    { value: `v:${HL}`, label: 'HL', title: 'Hyperliquid funding, highest first' },
    { value: 'abs', label: '|HL|', title: 'Largest absolute Hyperliquid funding first' },
    { value: 'spread', label: 'SPREAD', title: 'Largest Hyperliquid minus CEX spread first' },
  ];

  const historyPanes = $derived<ChartPane[]>(
    history.data && symbol
      ? [
          {
            id: 'funding',
            name: `${symbol} HL ${unitLabel}`,
            kind: 'baseline',
            points: history.data.map((p) => ({
              time: p.time,
              value: inUnit(p.value, settings.unit),
            })),
            format: (v) => signedPercent(v, settings.unit === 'apr' ? 2 : 4),
          },
        ]
      : [],
  );
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={funding.lastUpdated}
  stale={funding.stale}
>
  {#snippet controls()}
    <Seg
      label="Rate unit"
      value={settings.unit}
      options={[
        { value: 'apr', label: 'APR', title: 'Annualised, percent a year' },
        { value: 'hourly', label: '1H', title: 'Percent an hour' },
      ]}
      onchange={(unit) => save({ unit })}
      fit={3}
    />
    <Seg
      label="Sort"
      value={SORT_MODES.some((m) => m.value === sort.key) ? sort.key : ''}
      options={SORT_MODES}
      onchange={(key) => save({ sortKey: key, sortDir: 'desc' })}
      fit={2}
    />
  {/snippet}
  {#snippet children()}
    <div class="layout">
      <div class="split">
        <div class="matrix">
          <Grid
            caption="Funding by coin and venue. Positive means longs pay shorts. Enter on a row sets the coin of this panel's link group and shows its history."
            {columns}
            {rows}
            keyOf={(r: MatrixRow) => r.coin}
            {sort}
            {onsort}
            current={symbol}
            onactivate={(r: MatrixRow) => workspaces.setSymbol(r.coin, panel.id)}
          >
            {#snippet cell(row: MatrixRow, column: GridColumn)}
              {#if column.key === 'coin'}
                {row.coin}
              {:else if column.key === 'spread'}
                {@const v = row.spread?.value ?? null}
                <Shade scale="diverging" step={fundingStep(v)}>
                  {formatRate(v, settings.unit)}
                </Shade>
              {:else if column.key === 'vs'}
                <span class="muted">{row.spread ? venueShort(row.spread.venue) : ''}</span>
              {:else}
                {@const v = row.rates[column.key.slice(2)] ?? null}
                <Shade scale="diverging" step={fundingStep(v)}>
                  {formatRate(v, settings.unit)}
                </Shade>
              {/if}
            {/snippet}
          </Grid>
        </div>
        <section class="history" aria-label="Funding history">
          {#if symbol === null}
            <p class="note">Select a coin row to see its Hyperliquid funding history.</p>
          {:else if history.data === null && history.error !== null}
            <p class="note">{errorMessage(history.error)}</p>
          {:else if history.data === null}
            <p class="note">Loading {symbol} funding history.</p>
          {:else if history.data.length < 2}
            <p class="note">
              Hyperliquid has {history.data.length === 0 ? 'no' : 'one'} funding settlement for {symbol}
              in the last {settings.historyDays} days, too few to chart.
            </p>
          {:else}
            <TimeChart
              panes={historyPanes}
              label="{symbol} Hyperliquid funding, hourly settlements over {settings.historyDays} days."
            />
          {/if}
        </section>
      </div>
    </div>
  {/snippet}
</PanelFrame>

<style>
  .layout {
    display: flex;
    flex-direction: column;
    height: 100%;
    container-type: inline-size;
  }
  .split {
    flex: 1 1 auto;
    min-height: 0;
    display: grid;
    grid-template-rows: minmax(0, 1fr) minmax(10rem, 35%);
  }
  .matrix {
    min-height: 0;
    overflow: auto;
  }
  .history {
    min-height: 0;
    border-top: 1px solid var(--rule);
  }
  @container (min-width: 110ch) {
    .split {
      grid-template-columns: minmax(0, 1fr) minmax(0, 40%);
      grid-template-rows: minmax(0, 1fr);
    }
    .history {
      border-top: 0;
      border-left: 1px solid var(--rule);
    }
  }
  .note {
    padding: var(--space-5);
    color: var(--text-2);
    max-width: 48ch;
  }
</style>
