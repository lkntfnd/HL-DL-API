<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { stream } from '../../api/stream.svelte';
  import { useResource } from '../../data/resource.svelte';
  import { direction, fundingRate, price, signedPercent, usd } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { PanelProps } from '../define';
  import { resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import type { WatchSettings, WatchSortKey } from './def';
  import { buildRows, sortRows, type QuoteRow } from './rows';
  import Icon from '../../ui/Icon.svelte';

  let { panel, symbol, focused }: PanelProps<'WATCH', WatchSettings> = $props();

  const prices = useResource(() => ({ endpoint: '/api/prices' }), { everyMs: 15_000 });
  const universe = useResource(() => ({ endpoint: '/api/universe' }), { everyMs: 60_000 });

  let liveMids = $state.raw<Record<string, number>>({});
  let ticks = $state.raw<Record<string, { dir: 'up' | 'down'; seq: number }>>({});

  onMount(() =>
    stream.on('mids', (event) => {
      const nextTicks = { ...ticks };
      const nextMids = { ...liveMids };
      for (const [coin, mid] of Object.entries(event.mids)) {
        const before = nextMids[coin];
        if (before !== undefined && mid !== before) {
          nextTicks[coin] = { dir: mid > before ? 'up' : 'down', seq: (ticks[coin]?.seq ?? 0) + 1 };
        }
        nextMids[coin] = mid;
      }
      liveMids = nextMids;
      ticks = nextTicks;
    }),
  );

  const settings = $derived(panel.settings);
  const rows = $derived(
    sortRows(
      buildRows(prices.data?.data ?? {}, universe.data?.data ?? {}, liveMids, settings.market),
      settings.sortKey,
      settings.sortDir,
    ),
  );

  const body = $derived<BodyState>(
    resourceState(prices, {
      what: 'quotes',
      isEmpty: () => rows.length === 0,
      empty:
        settings.market === 'hip3'
          ? 'No HIP-3 markets are known to the server yet.'
          : 'The server has no market data yet. It fills within a minute of startup.',
    }),
  );

  const columns: { key: WatchSortKey; label: string; numeric: boolean; drop?: string }[] = [
    { key: 'coin', label: 'COIN', numeric: false },
    { key: 'mid', label: 'MID', numeric: true },
    { key: 'change', label: '24H %', numeric: true },
    { key: 'funding', label: 'FUND 1H', numeric: true },
    { key: 'oi', label: 'OI', numeric: true, drop: 'drop2' },
    { key: 'volume', label: 'VOL 24H', numeric: true, drop: 'drop1' },
  ];

  function sortBy(key: WatchSortKey) {
    const sortDir =
      settings.sortKey === key
        ? settings.sortDir === 'asc'
          ? 'desc'
          : 'asc'
        : key === 'coin'
          ? 'asc'
          : 'desc';
    workspaces.updateSettings(panel.id, { sortKey: key, sortDir });
  }

  function ariaSort(key: WatchSortKey): 'ascending' | 'descending' | 'none' {
    if (settings.sortKey !== key) return 'none';
    return settings.sortDir === 'asc' ? 'ascending' : 'descending';
  }

  let activeCoin = $state<string | null>(null);
  const activeIndex = $derived(
    Math.max(
      0,
      rows.findIndex((r) => r.coin === (activeCoin ?? symbol)),
    ),
  );
  let tbody = $state<HTMLTableSectionElement>();

  async function moveTo(index: number) {
    const row = rows[Math.min(Math.max(index, 0), rows.length - 1)];
    if (!row) return;
    activeCoin = row.coin;
    await tick();
    tbody?.querySelector<HTMLElement>(`tr[data-coin="${CSS.escape(row.coin)}"]`)?.focus();
  }

  function select(row: QuoteRow) {
    activeCoin = row.coin;
    workspaces.setSymbol(row.coin, panel.id);
  }

  function onRowKey(e: KeyboardEvent, row: QuoteRow, index: number) {
    const page = 20;
    const moves: Record<string, number> = {
      ArrowDown: index + 1,
      ArrowUp: index - 1,
      PageDown: index + page,
      PageUp: index - page,
      Home: 0,
      End: rows.length - 1,
    };
    const target = moves[e.key];
    if (target !== undefined && !e.altKey) {
      e.preventDefault();
      void moveTo(target);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      select(row);
    }
  }
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={prices.lastUpdated}
  stale={prices.stale}
>
  {#snippet children()}
    <div class="fit">
      <table>
        <caption class="visually-hidden">
          Perpetual quotes. Enter or click on a row sets the coin of this panel's link group.
        </caption>
        <colgroup>
          <col class="c-coin" />
          <col class="c-mid" />
          <col class="c-pct" />
          <col class="c-fund" />
          <col class="c-usd drop2" />
          <col class="c-usd drop1" />
        </colgroup>
        <thead>
          <tr>
            {#each columns as column (column.key)}
              <th
                scope="col"
                class={column.drop}
                class:num={column.numeric}
                aria-sort={ariaSort(column.key)}
              >
                <button type="button" onclick={() => sortBy(column.key)}>
                  {#if settings.sortKey === column.key}
                    <Icon name={settings.sortDir === 'asc' ? 'sort-asc' : 'sort-desc'} />
                  {/if}
                  <span>{column.label}</span>
                </button>
              </th>
            {/each}
          </tr>
        </thead>
        <tbody bind:this={tbody}>
          {#each rows as row, i (row.coin)}
            {@const t = ticks[row.coin]}
            <tr
              data-coin={row.coin}
              tabindex={i === activeIndex ? 0 : -1}
              aria-current={row.coin === symbol ? 'true' : undefined}
              onclick={() => select(row)}
              onkeydown={(e) => onRowKey(e, row, i)}
            >
              <th scope="row" class="coin">{row.coin}</th>
              <td class="num">
                {#key t?.seq}
                  <span class="mid" data-tick={t?.dir}>{price(row.mid)}</span>
                {/key}
              </td>
              <td class="num {direction(row.change)}">{signedPercent(row.change)}</td>
              <td class="num {direction(row.funding)}">{fundingRate(row.funding)}</td>
              <td class="num drop2">{usd(row.oiUsd)}</td>
              <td class="num drop1">{usd(row.volumeUsd)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/snippet}
</PanelFrame>

<style>
  .fit {
    container-type: inline-size;
  }
  table {
    width: 100%;
    min-width: calc(56ch + 12 * var(--space-3) + 12px);
    table-layout: fixed;
  }
  /* Whole columns go before any number is clipped at the panel edge. */
  @container (width < calc(56ch + 84px)) {
    table {
      min-width: calc(48ch + 72px);
    }
    .drop1 {
      display: none;
    }
  }
  @container (width < calc(48ch + 72px)) {
    table {
      min-width: calc(40ch + 60px);
    }
    .drop2 {
      display: none;
    }
  }
  .c-coin {
    width: calc(12ch + 2 * var(--space-3));
  }
  .c-mid {
    width: calc(11ch + 2 * var(--space-3));
  }
  .c-pct {
    width: calc(8ch + 2 * var(--space-3));
  }
  .c-fund {
    width: calc(9ch + 2 * var(--space-3));
  }
  .c-usd {
    width: calc(8ch + 2 * var(--space-3));
  }
  thead th {
    position: sticky;
    top: 0;
    z-index: 1;
    height: var(--row-h);
    padding: 0;
    background: var(--panel);
    border-bottom: 1px solid var(--rule);
    font-weight: 400;
    text-align: left;
  }
  thead button {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    height: 100%;
    padding: 0 var(--space-3);
    background: transparent;
    border: 0;
    color: var(--text-3);
    font-size: var(--fs-2);
    white-space: nowrap;
  }
  thead th.num button {
    justify-content: flex-end;
  }
  thead button:hover {
    color: var(--amber);
  }
  th[aria-sort='ascending'] button,
  th[aria-sort='descending'] button {
    color: var(--amber);
  }
  .num,
  thead th.num {
    text-align: right;
  }
  tbody tr {
    cursor: pointer;
  }
  tbody tr:hover {
    background: var(--panel-raised);
  }
  tbody tr[aria-current='true'] {
    background: var(--amber-wash);
  }
  tbody tr[aria-current='true'] .coin {
    color: var(--amber);
  }
  tbody tr:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  td,
  tbody th {
    height: var(--row-h);
    padding: 0 var(--space-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text);
  }
  .coin {
    font-weight: 700;
    text-align: left;
  }
  .mid {
    padding: 0 var(--space-1);
  }
  .mid[data-tick='up'] {
    animation: tick-up 900ms ease-out;
  }
  .mid[data-tick='down'] {
    animation: tick-down 900ms ease-out;
  }
  @keyframes tick-up {
    from {
      background: var(--up-wash);
      color: var(--up);
    }
  }
  @keyframes tick-down {
    from {
      background: var(--down-wash);
      color: var(--down);
    }
  }
</style>
