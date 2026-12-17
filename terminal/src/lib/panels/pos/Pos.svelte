<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { stream } from '../../api/stream.svelte';
  import { useResource } from '../../data/resource.svelte';
  import { direction, price, signedUsd, size, usd } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { PanelProps } from '../define';
  import { errorMessage, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import {
    PROXIMITY_EMPTY_PCT,
    PROXIMITY_FULL_PCT,
    PROXIMITY_HOT_PCT,
    proximity,
    proximityStep,
  } from '../_positions/distance';
  import { openWallet } from '../../command/open-wallet';
  import { COPY_BLOCKED_NOTICE, copyText } from '../_positions/clipboard';
  import SortHeader from '../_positions/SortHeader.svelte';
  import { ariaSort, nextSort, rowTarget } from '../_positions/table';
  import WalletCell from '../_positions/WalletCell.svelte';
  import '../_positions/table.css';
  import '../toolbar.css';
  import { fit } from '../../ui/fit';
  import type { PosSettings, PosSortKey } from './def';
  import { filterRows, MAX_DISTANCE_PCT, rowsFromBooks, sortPositions, type PosRow } from './rows';

  let { panel, symbol, focused }: PanelProps<'POS', PosSettings> = $props();

  const MAX_ROWS = 500;
  const MIN_USD_CHOICES = [0, 100_000, 1_000_000, 10_000_000];
  const settings = $derived(panel.settings);
  const coin = $derived(settings.linkedOnly ? symbol : null);

  const one = useResource(
    () =>
      coin === null
        ? null
        : {
            endpoint: '/api/positions.json',
            query: { coin, market: settings.market, limit: 500 },
          },
    { everyMs: 15_000 },
  );
  const all = useResource(
    () =>
      coin !== null
        ? null
        : { endpoint: '/api/positions/all.json', query: { market: settings.market } },
    { everyMs: 30_000 },
  );

  const view = $derived(coin === null ? all : one);
  const source = $derived.by((): PosRow[] | null => {
    if (coin === null) return all.data ? rowsFromBooks(Object.values(all.data.coins)) : null;
    return one.data ? rowsFromBooks([one.data]) : null;
  });
  const matching = $derived(
    source === null
      ? []
      : sortPositions(filterRows(source, settings), settings.sortKey, settings.sortDir),
  );
  const rows = $derived(matching.slice(0, MAX_ROWS));

  onMount(() => {
    let timer: ReturnType<typeof setTimeout> | null = null;
    const off = stream.on('position_change', (change) => {
      if (timer !== null || (coin !== null && change.coin !== coin)) return;
      timer = setTimeout(() => {
        timer = null;
        view.refresh();
      }, 2_000);
    });
    return () => {
      off();
      if (timer !== null) clearTimeout(timer);
    };
  });

  const market = $derived(
    settings.market === 'all'
      ? ''
      : ` on the ${settings.market === 'hip3' ? 'HIP-3 dexes' : 'main dex'}`,
  );
  const note = $derived.by(() => {
    if (source === null || rows.length > 0) return null;
    if (source.length === 0) {
      return coin === null
        ? null
        : `No tracked wallet holds a ${coin} position${market}. Turn off ${coin} ONLY to see every coin.`;
    }
    const scope = [
      settings.side === 'all' ? null : `${settings.side}s`,
      settings.minUsd > 0 ? `of at least ${usd(settings.minUsd)}` : null,
    ].filter(Boolean);
    const one = source.length === 1;
    return `${one ? 'The one tracked position is not' : `None of the ${source.length} tracked positions are`} ${scope.join(' ')}. Widen the filter to see ${one ? 'it' : 'them'}.`;
  });

  const body = $derived.by((): BodyState => {
    if (source === null) {
      if (view.error) {
        return { kind: 'error', message: errorMessage(view.error), retry: () => view.refresh() };
      }
      return { kind: 'loading', what: coin ? `${coin} whale positions` : 'whale positions' };
    }
    if (source.length === 0 && coin === null) {
      return {
        kind: 'warming',
        message: `No tracked wallet holds a position${market} yet. The server adds wallets as whale trades print and refreshes their positions every few minutes.`,
      };
    }
    return { kind: 'ready' };
  });

  function save(patch: Partial<PosSettings>) {
    workspaces.updateSettings(panel.id, patch);
  }

  const sort = $derived({ key: settings.sortKey, dir: settings.sortDir });
  function sortOn(key: PosSortKey) {
    const textual = key === 'wallet' || key === 'coin' || key === 'side' || key === 'distance';
    const next = nextSort(sort, key, textual ? 'asc' : 'desc');
    save({ sortKey: next.key, sortDir: next.dir });
  }

  type Column = {
    key: PosSortKey;
    label: string;
    numeric: boolean;
    title?: string;
    drop?: number;
  };
  const lead = $derived(
    (
      [
        { key: 'wallet', label: 'WALLET', numeric: false },
        { key: 'coin', label: 'COIN', numeric: false },
        { key: 'side', label: 'SIDE', numeric: false },
        { key: 'notional', label: 'NOTIONAL', numeric: true },
        {
          key: 'distance',
          label: 'DIST %',
          numeric: true,
          title: 'Distance from mark to liquidation price',
        },
      ] as Column[]
    ).filter((c) => c.key !== 'coin' || coin === null),
  );
  const rest: Column[] = [
    { key: 'liq', label: 'LIQ PX', numeric: true, title: 'Liquidation price' },
    { key: 'mark', label: 'MARK', numeric: true, drop: 2 },
    { key: 'entry', label: 'ENTRY', numeric: true, drop: 1 },
    { key: 'size', label: 'SIZE', numeric: true, drop: 3 },
    { key: 'pnl', label: 'UPNL', numeric: true, title: 'Unrealized profit and loss' },
    { key: 'leverage', label: 'LEV ×', numeric: true, title: 'Leverage', drop: 4 },
  ];

  let activeKey = $state<string | null>(null);
  let notice = $state('');
  const activeIndex = $derived(
    Math.max(
      0,
      rows.findIndex((r) => r.key === activeKey),
    ),
  );
  let tbody = $state<HTMLTableSectionElement>();

  async function moveTo(index: number) {
    const row = rows[index];
    if (!row) return;
    activeKey = row.key;
    await tick();
    tbody?.querySelector<HTMLElement>(`tr[data-key="${CSS.escape(row.key)}"]`)?.focus();
  }

  function open(row: PosRow) {
    activeKey = row.key;
    openWallet(row.address, panel.id);
  }

  function setCoin(row: PosRow) {
    activeKey = row.key;
    workspaces.setSymbol(row.coin, panel.id);
  }

  async function copy(row: PosRow) {
    notice = (await copyText(row.address)) ? 'ADDRESS COPIED' : COPY_BLOCKED_NOTICE;
    setTimeout(() => (notice = ''), 1_500);
  }

  function onRowKey(e: KeyboardEvent, row: PosRow, index: number) {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const target = rowTarget(e.key, index, rows.length);
    if (target !== null) {
      e.preventDefault();
      void moveTo(target);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      open(row);
    } else if (e.key === 's' || e.key === 'S') {
      e.preventDefault();
      setCoin(row);
    } else if (e.key === 'c' || e.key === 'C') {
      e.preventDefault();
      void copy(row);
    }
  }
</script>

{#snippet header(column: Column)}
  <SortHeader
    label={column.label}
    title={column.title}
    numeric={column.numeric}
    sort={ariaSort(sort, column.key)}
    onsort={() => sortOn(column.key)}
    drop={column.drop}
  />
{/snippet}

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={view.lastUpdated}
  stale={view.stale}
>
  {#snippet children()}
    <div class="pcontain">
      <div class="ptoolbar" role="group" aria-label="Position filters" {@attach fit}>
        <span class="group" role="group" aria-label="Side">
          {#each [['all', 'ALL'], ['long', 'LONG'], ['short', 'SHORT']] as const as [value, text] (value)}
            <button
              type="button"
              aria-pressed={settings.side === value}
              onclick={() => save({ side: value })}
            >
              {text}
            </button>
          {/each}
        </span>
        <label data-fit="3">
          <span>MKT</span>
          <select
            value={settings.market}
            aria-label="MKT market"
            onchange={(e) => save({ market: e.currentTarget.value as PosSettings['market'] })}
          >
            <option value="all">ALL</option>
            <option value="crypto">MAIN</option>
            <option value="hip3">HIP-3</option>
          </select>
        </label>
        <label>
          <span>MIN</span>
          <select
            value={settings.minUsd}
            aria-label="Minimum notional"
            onchange={(e) => save({ minUsd: Number(e.currentTarget.value) })}
          >
            {#each MIN_USD_CHOICES as choice (choice)}
              <option value={choice}>{choice === 0 ? 'ALL' : usd(choice)}</option>
            {/each}
            {#if !MIN_USD_CHOICES.includes(settings.minUsd)}
              <option value={settings.minUsd}>{usd(settings.minUsd)}</option>
            {/if}
          </select>
        </label>
        <button
          type="button"
          aria-pressed={coin !== null}
          disabled={symbol === null}
          title={symbol === null ? 'Set a coin to narrow the table' : `Show only ${symbol}`}
          data-fit="2"
          onclick={() => save({ linkedOnly: !settings.linkedOnly })}
        >
          {symbol ?? 'COIN'} ONLY
        </button>
        <span class="count" data-fit={notice ? undefined : 1}>
          <span class="pnotice" role="status">{notice}</span>{#if !notice}{rows.length <
            matching.length
              ? `${rows.length} OF ${matching.length}`
              : rows.length} SHOWN{/if}
        </span>
      </div>
      {#if note}
        <p class="pempty">{note}</p>
      {:else}
        <table class="ptable" style:--ptable-top="var(--bar-h)" class:all-coins={coin === null}>
          <caption class="visually-hidden">
            Positions of tracked whale wallets. Arrow keys move between rows. Enter opens the wallet
            in a WALLET panel, S sets the row's coin for this panel's link group, C copies the
            address. The bar grows on a log scale as the position nears liquidation: full at {PROXIMITY_FULL_PCT}
            % or closer, empty at {PROXIMITY_EMPTY_PCT} % or more, brightest under {PROXIMITY_HOT_PCT}
            %.
          </caption>
          <colgroup>
            <col class="c-wallet" />
            {#if coin === null}<col class="c-coin" />{/if}
            <col class="c-side" />
            <col class="c-usd" />
            <col class="c-dist" />
            <col class="c-bar" />
            <col class="c-px" />
            <col class="c-px" data-drop="2" />
            <col class="c-px" data-drop="1" />
            <col class="c-size" data-drop="3" />
            <col class="c-usd" />
            <col class="c-lev" data-drop="4" />
          </colgroup>
          <thead>
            <tr>
              {#each lead as column (column.key)}
                {@render header(column)}
              {/each}
              <th scope="col"><span class="visually-hidden">Closeness to liquidation</span></th>
              {#each rest as column (column.key)}
                {@render header(column)}
              {/each}
            </tr>
          </thead>
          <tbody bind:this={tbody}>
            {#each rows as row, i (row.key)}
              <tr
                data-key={row.key}
                tabindex={i === activeIndex ? 0 : -1}
                data-selected={row.key === activeKey ? '' : undefined}
                class:linked={row.coin === symbol}
                onclick={() => open(row)}
                onkeydown={(e) => onRowKey(e, row, i)}
              >
                <td><WalletCell address={row.address} identity={row.identity} /></td>
                {#if coin === null}
                  <td class="coin strong">
                    <button
                      type="button"
                      class="coin-link"
                      tabindex="-1"
                      title="Set {row.coin} for this link group"
                      onclick={(e) => {
                        e.stopPropagation();
                        setCoin(row);
                      }}
                    >
                      {row.coin}
                    </button>
                  </td>
                {/if}
                <td class={row.side === 'long' ? 'up' : 'down'}>
                  {row.side === 'long' ? 'LONG' : 'SHORT'}
                </td>
                <td class="num strong">{usd(row.notional)}</td>
                <td class="num strong">
                  {row.far
                    ? `>${MAX_DISTANCE_PCT}`
                    : row.distance === null
                      ? '--'
                      : row.distance.toFixed(2)}
                </td>
                <td class="bar-cell" aria-hidden="true">
                  <span class="prox-track">
                    <span
                      class="bar"
                      data-heat={proximityStep(row.distance)}
                      style:width="{proximity(row.distance) * 100}%"
                    ></span>
                  </span>
                </td>
                <td class="num">{price(row.liq)}</td>
                <td class="num" data-drop="2">{price(row.mark)}</td>
                <td class="num" data-drop="1">{price(row.entry)}</td>
                <td class="num" data-drop="3">{size(row.size)}</td>
                <td class="num {direction(row.pnl)}">{signedUsd(row.pnl)}</td>
                <td class="num" data-drop="4">
                  {row.leverage === null ? '--' : row.leverage.toFixed(1)}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
    </div>
  {/snippet}
</PanelFrame>

<style>
  table {
    min-width: calc(86ch + 24 * var(--space-3) + 6ch);
  }
  table.all-coins {
    min-width: calc(96ch + 26 * var(--space-3) + 6ch);
  }
  .c-wallet {
    width: calc(24ch + 2 * var(--space-3));
  }
  .c-coin {
    width: calc(9ch + 2 * var(--space-3));
  }
  .c-side {
    width: calc(5ch + 2 * var(--space-3));
  }
  .c-size {
    width: calc(9ch + 2 * var(--space-3));
  }
  .c-usd {
    width: calc(9ch + 2 * var(--space-3));
  }
  .c-px {
    width: calc(10ch + 2 * var(--space-3));
  }
  .c-lev {
    width: calc(6ch + 2 * var(--space-3));
  }
  .c-dist {
    width: calc(7ch + 2 * var(--space-3));
  }
  .c-bar {
    width: calc(10ch + 2 * var(--space-3));
  }
  /* Whole columns go before any number is clipped at the panel edge. */
  @container (width < calc(109ch + 132px)) {
    table:not(.all-coins) :global([data-drop='1']) {
      display: none;
    }
  }
  @container (width < calc(99ch + 120px)) {
    table:not(.all-coins) :global([data-drop='2']) {
      display: none;
    }
  }
  @container (width < calc(89ch + 108px)) {
    table:not(.all-coins) :global([data-drop='3']) {
      display: none;
    }
  }
  @container (width < calc(80ch + 96px)) {
    table:not(.all-coins) :global([data-drop='4']) {
      display: none;
    }
  }
  @container (width < calc(118ch + 144px)) {
    table.all-coins :global([data-drop='1']) {
      display: none;
    }
  }
  @container (width < calc(108ch + 132px)) {
    table.all-coins :global([data-drop='2']) {
      display: none;
    }
  }
  @container (width < calc(98ch + 120px)) {
    table.all-coins :global([data-drop='3']) {
      display: none;
    }
  }
  @container (width < calc(89ch + 108px)) {
    table.all-coins :global([data-drop='4']) {
      display: none;
    }
  }
  .coin-link {
    padding: 0;
    background: transparent;
    border: 0;
    color: inherit;
    font-weight: inherit;
  }
  .coin-link:hover {
    color: var(--amber);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
</style>
