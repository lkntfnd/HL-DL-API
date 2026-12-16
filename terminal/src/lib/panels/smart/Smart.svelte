<script lang="ts">
  import type { components } from '../../api/schema';
  import { useResource } from '../../data/resource.svelte';
  import { direction, signedPercent, signedUsd, usd } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import Grid from '../_derivs/Grid.svelte';
  import type { GridColumn } from '../_derivs/grid';
  import Seg from '../_derivs/Seg.svelte';
  import { nextSort, sortBy, type SortState } from '../_derivs/sort';
  import { openWallet } from '../../command/open-wallet';
  import type { PanelProps } from '../define';
  import { resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import { SIGNAL_WINDOWS, type SignalSortKey, type SmartSettings } from './def';
  import { rankRows, SIGNAL_LABEL, signalEndpoint, sortSignals, type RankRow } from './signals';

  type SmartSignal = components['schemas']['SmartSignal'];

  let { panel, symbol, focused }: PanelProps<'SMART', SmartSettings> = $props();
  const settings = $derived(panel.settings);
  const onSignals = $derived(settings.tab === 'signals');

  const signals = useResource(
    () => (onSignals ? { endpoint: signalEndpoint(settings.window) } : null),
    { everyMs: 30_000 },
  );
  const rankings = useResource(
    () => (onSignals ? null : { endpoint: '/api/smart_money/rankings.json' }),
    { everyMs: 120_000 },
  );
  const leaderboard = useResource(
    () =>
      onSignals || settings.cohort !== 'smart'
        ? null
        : { endpoint: '/api/smart_money/leaderboard.json', query: { limit: 500 } },
    { everyMs: 60_000 },
  );

  const signalRows = $derived(
    sortSignals(signals.data?.data ?? [], settings.sortKey, settings.sortDir),
  );

  let rankSort = $state<SortState>({ key: 'rank', dir: 'asc' });
  const RANK_VALUE: Record<string, (r: RankRow) => number | string | null> = {
    rank: (r) => r.rank,
    name: (r) => r.name,
    equity: (r) => r.equity,
    pnlMonth: (r) => r.pnlMonth,
    roiMonthPct: (r) => r.roiMonthPct,
    pnlAll: (r) => r.pnlAll,
    netUsd: (r) => r.netUsd,
  };
  const wallets = $derived(
    rankings.data
      ? sortBy(
          rankRows(rankings.data[settings.cohort], leaderboard.data),
          RANK_VALUE[rankSort.key] ?? RANK_VALUE['rank']!,
          rankSort.dir,
          (r) => r.address,
        )
      : [],
  );

  const body = $derived.by((): BodyState => {
    if (onSignals) {
      const state = resourceState(signals, {
        what: `${settings.window} smart money signals`,
        isEmpty: (d) => d.data.length === 0,
        empty: '',
      });
      return state.kind === 'empty'
        ? {
            kind: 'warming',
            message: `Signals compare cohort positions with a sample at least ${settings.window} old, so they need 10 to 60 minutes of server uptime (a day for 24H). The smart and dumb cohorts also need the leaderboard read and their wallets tracked.`,
          }
        : state;
    }
    const state = resourceState(rankings, {
      what: 'leaderboard rankings',
      isEmpty: (d) => d.rankings_updated === 0,
      empty: '',
    });
    if (state.kind === 'empty') {
      return {
        kind: 'warming',
        message:
          'The Hyperliquid leaderboard has not been read yet. The server reads it shortly after startup when HLDL_SMART_MONEY is on.',
      };
    }
    if (state.kind === 'ready' && wallets.length === 0) {
      return { kind: 'empty', message: `The ${settings.cohort} cohort has no wallets.` };
    }
    return state;
  });

  const view = $derived(onSignals ? signals : rankings);

  const signalColumns: GridColumn[] = [
    { key: 'coin', label: 'COIN', width: '12ch', sortable: true, rowHeader: true },
    { key: 'signal', label: 'SIGNAL', width: '14ch', sortable: true },
    {
      key: 'smartChange',
      label: 'SMART Δ',
      width: '11ch',
      numeric: true,
      sortable: true,
      title: 'Change of the smart cohort net position over the window. Sorted by size.',
    },
    {
      key: 'dumbChange',
      label: 'DUMB Δ',
      width: '11ch',
      numeric: true,
      sortable: true,
      title: 'Change of the dumb cohort net position over the window. Sorted by size.',
    },
    { key: 'smartNet', label: 'SMART NET', width: '11ch', numeric: true, sortable: true },
    { key: 'dumbNet', label: 'DUMB NET', width: '11ch', numeric: true, sortable: true },
    {
      key: 'wallets',
      label: 'SMART L/S',
      width: '10ch',
      numeric: true,
      title: 'Smart wallets long / short',
    },
  ];

  const rankColumns = $derived<GridColumn[]>([
    { key: 'rank', label: '#', width: '5ch', numeric: true, sortable: true },
    { key: 'name', label: 'WALLET', width: '18ch', sortable: true, rowHeader: true },
    { key: 'equity', label: 'EQUITY', width: '10ch', numeric: true, sortable: true },
    { key: 'pnlMonth', label: 'PNL 30D', width: '11ch', numeric: true, sortable: true },
    { key: 'roiMonthPct', label: 'ROI 30D', width: '10ch', numeric: true, sortable: true },
    { key: 'pnlAll', label: 'PNL ALL', width: '11ch', numeric: true, sortable: true },
    ...(settings.cohort === 'smart'
      ? [
          {
            key: 'netUsd',
            label: 'NET POS',
            width: '11ch',
            numeric: true,
            sortable: true,
            title: 'Net of tracked positions, long minus short',
          },
        ]
      : []),
  ]);

  function save(patch: Partial<SmartSettings>) {
    workspaces.updateSettings(panel.id, patch);
  }

  function onSignalSort(key: string) {
    const next = nextSort({ key: settings.sortKey, dir: settings.sortDir }, key as SignalSortKey, [
      'coin',
    ]);
    save({ sortKey: next.key, sortDir: next.dir });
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
      value={settings.tab}
      options={[
        { value: 'signals', label: 'SIGNALS' },
        { value: 'rankings', label: 'WALLETS' },
      ]}
      onchange={(tab) => save({ tab })}
      fit={3}
    />
    {#if onSignals}
      <Seg
        label="Window"
        value={settings.window}
        options={SIGNAL_WINDOWS.map((w) => ({ value: w, label: w.toUpperCase() }))}
        onchange={(window) => save({ window })}
        fit={2}
      />
    {:else}
      <Seg
        label="Cohort"
        value={settings.cohort}
        options={[
          { value: 'smart', label: 'SMART', title: 'Top wallets by 30-day PnL' },
          { value: 'dumb', label: 'DUMB', title: 'Bottom wallets by 30-day PnL' },
        ]}
        onchange={(cohort) => save({ cohort })}
        fit={2}
      />
    {/if}
  {/snippet}
  {#snippet children()}
    {#if onSignals}
      <Grid
        caption="Smart and dumb money net position change per coin over {settings.window}. Accumulating means smart net rose while dumb net did not. Enter on a row sets the coin of this panel's link group."
        columns={signalColumns}
        rows={signalRows}
        keyOf={(r: SmartSignal) => r.coin}
        sort={{ key: settings.sortKey, dir: settings.sortDir }}
        onsort={onSignalSort}
        current={symbol}
        onactivate={(r: SmartSignal) => workspaces.setSymbol(r.coin, panel.id)}
      >
        {#snippet cell(row: SmartSignal, column: GridColumn)}
          {#if column.key === 'coin'}
            {row.coin}
          {:else if column.key === 'signal'}
            <span class="signal" data-signal={row.signal}>{SIGNAL_LABEL[row.signal]}</span>
          {:else if column.key === 'smartChange'}
            <span class={direction(row.smart_net_change_usd)}>
              {signedUsd(row.smart_net_change_usd)}
            </span>
          {:else if column.key === 'dumbChange'}
            <span class={direction(row.dumb_net_change_usd)}>
              {signedUsd(row.dumb_net_change_usd)}
            </span>
          {:else if column.key === 'smartNet'}
            {signedUsd(row.smart_net_usd)}
          {:else if column.key === 'dumbNet'}
            {signedUsd(row.dumb_net_usd)}
          {:else}
            {row.smart_long_wallets}/{row.smart_short_wallets}
          {/if}
        {/snippet}
      </Grid>
    {:else}
      <Grid
        caption="{settings.cohort === 'smart'
          ? 'Top'
          : 'Bottom'} Hyperliquid leaderboard wallets by 30-day PnL. Enter on a row opens the wallet in a new WALLET panel to the right."
        columns={rankColumns}
        rows={wallets}
        keyOf={(r: RankRow) => r.address}
        sort={rankSort}
        onsort={(key) => (rankSort = nextSort(rankSort, key, ['rank', 'name']))}
        onactivate={(r: RankRow) => openWallet(r.address, panel.id)}
      >
        {#snippet cell(row: RankRow, column: GridColumn)}
          {#if column.key === 'rank'}
            <span class="muted">{row.rank}</span>
          {:else if column.key === 'name'}
            <span title={row.address}>{row.name}</span>
          {:else if column.key === 'equity'}
            {usd(row.equity)}
          {:else if column.key === 'pnlMonth'}
            <span class={direction(row.pnlMonth)}>{signedUsd(row.pnlMonth)}</span>
          {:else if column.key === 'roiMonthPct'}
            <span class={direction(row.roiMonthPct)}>{signedPercent(row.roiMonthPct, 1)}</span>
          {:else if column.key === 'pnlAll'}
            <span class={direction(row.pnlAll)}>{signedUsd(row.pnlAll)}</span>
          {:else}
            {signedUsd(row.netUsd)}
          {/if}
        {/snippet}
      </Grid>
    {/if}
  {/snippet}
</PanelFrame>

<style>
  .signal[data-signal='accumulating'] {
    color: var(--up);
  }
  .signal[data-signal='distributing'] {
    color: var(--down);
  }
  .signal[data-signal='mixed'] {
    color: var(--text-3);
  }
</style>
