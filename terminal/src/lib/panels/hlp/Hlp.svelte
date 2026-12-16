<script lang="ts">
  import { onMount } from 'svelte';
  import type { components } from '../../api/schema';
  import { stream } from '../../api/stream.svelte';
  import { clock } from '../../data/clock.svelte';
  import { useResource } from '../../data/resource.svelte';
  import { age, direction, price, signedSize, signedUsd, usd, utcDateTime } from '../../format';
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
  import type { HlpSettings, HlpSortKey } from './def';
  import { HLP_HOURS, mergeFlips, roundHours, sideWord, sortNets } from './hlp';
  import ZScale from './ZScale.svelte';

  type HlpNet = components['schemas']['HlpNet'];
  type HlpFlip = components['schemas']['HlpFlip'];

  let { panel, symbol, focused }: PanelProps<'HLP', HlpSettings> = $props();
  const settings = $derived(panel.settings);
  const hours = $derived(roundHours(settings.hours));
  const FLIP_LIMIT = 50;

  const positions = useResource(() => ({ endpoint: '/api/hlp/positions' }), { everyMs: 30_000 });
  const deltas = useResource(() => ({ endpoint: '/api/hlp/deltas', query: { hours } }), {
    everyMs: 60_000,
  });
  const sentiment = useResource(() => ({ endpoint: '/api/hlp/sentiment', query: { hours } }), {
    everyMs: 60_000,
  });
  const flips = useResource(() => ({ endpoint: '/api/hlp/flips', query: { limit: FLIP_LIMIT } }), {
    everyMs: 120_000,
  });
  const liquidators = useResource(() => ({ endpoint: '/api/hlp/liquidators/status' }), {
    everyMs: 30_000,
  });

  let liveFlips = $state.raw<HlpFlip[]>([]);
  onMount(() => {
    let queue: HlpFlip[] = [];
    let frame: number | null = null;
    const off = stream.on('hlp_flip', (flip) => {
      queue.push(flip);
      frame ??= requestAnimationFrame(() => {
        frame = null;
        liveFlips = mergeFlips(queue, liveFlips, FLIP_LIMIT);
        queue = [];
      });
    });
    return () => {
      off();
      if (frame !== null) cancelAnimationFrame(frame);
    };
  });

  const summary = $derived(positions.data?.summary ?? null);
  const nets = $derived(
    sortNets(positions.data?.combined ?? [], settings.sortKey, settings.sortDir),
  );
  const flipRows = $derived(mergeFlips(liveFlips, flips.data?.data ?? [], FLIP_LIMIT));
  const deltaPoints = $derived(deltas.data?.points ?? []);

  const body = $derived.by((): BodyState => {
    const state = resourceState(positions, {
      what: 'HLP vault positions',
      isEmpty: (d) => d.summary === null,
      empty: '',
    });
    return state.kind === 'empty'
      ? {
          kind: 'warming',
          message:
            'The HLP vaults have not been read yet. The server polls them once a minute when HLDL_HLP is on.',
        }
      : state;
  });

  const panes = $derived<ChartPane[]>([
    {
      id: 'delta',
      name: 'NET DELTA',
      kind: 'baseline',
      points: deltaPoints.map((p) => ({ time: p.time, value: p.net_delta_usd })),
      format: signedUsd,
    },
  ]);

  const netColumns: GridColumn[] = [
    { key: 'coin', label: 'COIN', width: '12ch', sortable: true, rowHeader: true },
    { key: 'side', label: 'SIDE', width: '7ch' },
    { key: 'abs', label: 'NET USD', width: '11ch', numeric: true, sortable: true },
    { key: 'size', label: 'SIZE', width: '11ch', numeric: true, sortable: true },
    { key: 'strategies', label: 'VAULTS', width: '8ch', numeric: true },
  ];
  const flipColumns: GridColumn[] = [
    { key: 'time', label: 'TIME UTC', width: '21ch' },
    { key: 'from', label: 'FROM', width: '15ch', numeric: true },
    { key: 'to', label: 'TO', width: '15ch', numeric: true },
    { key: 'btc', label: 'BTC', width: '10ch', numeric: true },
  ];

  function onsort(key: string) {
    const next = nextSort({ key: settings.sortKey, dir: settings.sortDir }, key as HlpSortKey, [
      'coin',
    ]);
    workspaces.updateSettings(panel.id, { sortKey: next.key, sortDir: next.dir });
  }

  const liq = $derived(liquidators.data);
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={positions.lastUpdated}
  stale={positions.stale}
>
  {#snippet controls()}
    <Seg
      label="Look-back"
      value={hours}
      options={HLP_HOURS.map((h) => ({ value: h, label: h < 72 ? `${h}H` : `${h / 24}D` }))}
      onchange={(h) => workspaces.updateSettings(panel.id, { hours: h })}
      fit={2}
    />
  {/snippet}
  {#snippet children()}
    <div class="wrap">
      {#if summary}
        <p class="line">
          <span>
            NET
            <strong class={direction(summary.net_delta_usd)}>
              {signedUsd(summary.net_delta_usd)}
              {sideWord(summary.net_delta_usd)}
            </strong>
          </span>
          <span>EQUITY {usd(summary.account_value)}</span>
          <span>GROSS {usd(summary.gross_usd)}</span>
          <span>VAULTS {summary.strategies}</span>
          <span>POSITIONS {summary.positions}</span>
        </p>
      {/if}
      {#if sentiment.data?.sentiment}
        <ZScale sentiment={sentiment.data.sentiment} />
      {:else if sentiment.error}
        <p class="note">{errorMessage(sentiment.error)}</p>
      {/if}
      <section class="chart" aria-label="Net delta history">
        {#if deltaPoints.length >= 2}
          <TimeChart
            {panes}
            label="HLP combined net delta in USD, one sample a minute over {hours} hours. Above zero is net long."
          />
        {:else if deltas.error}
          <p class="note">{errorMessage(deltas.error)}</p>
        {:else}
          <p class="note">
            Net delta is sampled once a minute. The chart fills as the server runs.
          </p>
        {/if}
      </section>
      <div class="tables">
        <section aria-label="Net position per coin">
          <h3>NET BY COIN</h3>
          <Grid
            caption="HLP combined net position per coin. Enter on a row sets the coin of this panel's link group."
            columns={netColumns}
            rows={nets}
            keyOf={(r: HlpNet) => r.coin}
            sort={{ key: settings.sortKey, dir: settings.sortDir }}
            {onsort}
            current={symbol}
            onactivate={(r: HlpNet) => workspaces.setSymbol(r.coin, panel.id)}
          >
            {#snippet cell(row: HlpNet, column: GridColumn)}
              {#if column.key === 'coin'}
                {row.coin}
              {:else if column.key === 'side'}
                <span class={direction(row.notional_usd)}>{sideWord(row.notional_usd)}</span>
              {:else if column.key === 'abs'}
                {signedUsd(row.notional_usd)}
              {:else if column.key === 'size'}
                {signedSize(row.size)}
              {:else}
                {row.strategies}
              {/if}
            {/snippet}
          </Grid>
        </section>
        <section aria-label="Net delta sign flips">
          <h3>FLIPS</h3>
          {#if flipRows.length === 0}
            <p class="note">The net delta has not changed sign since the server started.</p>
          {:else}
            <Grid
              caption="Times the HLP net delta changed sign, newest first."
              columns={flipColumns}
              rows={flipRows}
              keyOf={(r: HlpFlip) => String(r.time)}
            >
              {#snippet cell(row: HlpFlip, column: GridColumn)}
                {#if column.key === 'time'}
                  {utcDateTime(row.time)}
                {:else if column.key === 'from'}
                  <span class={direction(row.from_delta_usd)}>
                    {signedUsd(row.from_delta_usd)}
                    {sideWord(row.from_delta_usd)}
                  </span>
                {:else if column.key === 'to'}
                  <span class={direction(row.to_delta_usd)}>
                    {signedUsd(row.to_delta_usd)}
                    {sideWord(row.to_delta_usd)}
                  </span>
                {:else}
                  {price(row.btc_px)}
                {/if}
              {/snippet}
            </Grid>
          {/if}
        </section>
      </div>
      <p class="line status">
        <span class="visually-hidden">Liquidator status:</span>
        {#if liq}
          <span>
            LIQUIDATOR FEED
            <strong>
              {liq.feed === null ? 'NOT RUNNING' : liq.feed.healthy ? 'HEALTHY' : 'UNHEALTHY'}
            </strong>
          </span>
          <span>
            LAST LIQ {liq.last_liquidation === null
              ? 'none since start'
              : `${age(liq.last_liquidation, clock.now)} ago`}
          </span>
          <span>1H {liq.windows['1h'].count} / {usd(liq.windows['1h'].usd)}</span>
          <span>24H {liq.windows['24h'].count} / {usd(liq.windows['24h'].usd)}</span>
          {#if liq.feed?.last_error}
            <span class="muted">{liq.feed.last_error}</span>
          {/if}
        {:else if liquidators.error}
          <span>LIQUIDATOR STATUS {errorMessage(liquidators.error)}</span>
        {:else}
          <span class="muted">Loading liquidator status.</span>
        {/if}
      </p>
    </div>
  {/snippet}
</PanelFrame>

<style>
  .wrap {
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    min-height: 100%;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-6);
    padding: var(--space-3) var(--space-4);
    border-bottom: 1px solid var(--rule);
    color: var(--text-2);
  }
  .line strong {
    font-weight: 700;
  }
  .status {
    border-top: 1px solid var(--rule);
    border-bottom: 0;
    margin-top: auto;
    font-size: var(--fs-2);
  }
  .chart {
    height: 14rem;
    flex: 0 0 auto;
    border-top: 1px solid var(--rule);
    border-bottom: 1px solid var(--rule);
  }
  .tables {
    display: grid;
    align-content: start;
  }
  @container (min-width: 110ch) {
    .tables {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
      column-gap: var(--space-4);
    }
  }
  h3 {
    padding: var(--space-4) var(--space-3) var(--space-2);
    color: var(--amber);
    font-size: var(--fs-2);
    font-weight: 700;
  }
  .note {
    padding: var(--space-4);
    color: var(--text-2);
    max-width: 56ch;
  }
</style>
