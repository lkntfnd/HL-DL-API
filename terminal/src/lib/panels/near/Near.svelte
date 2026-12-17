<script lang="ts">
  import { tick } from 'svelte';
  import { clock } from '../../data/clock.svelte';
  import { useResource } from '../../data/resource.svelte';
  import { price, usd } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { PanelProps } from '../define';
  import { errorMessage, resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import type { PosRow } from '../pos/rows';
  import { openWallet } from '../../command/open-wallet';
  import { COPY_BLOCKED_NOTICE, copyText } from '../_positions/clipboard';
  import { proximity, proximityStep } from '../_positions/distance';
  import SortHeader from '../_positions/SortHeader.svelte';
  import { ariaSort, nextSort, rowTarget } from '../_positions/table';
  import WalletCell from '../_positions/WalletCell.svelte';
  import { shortAddress } from '../_positions/wallet';
  import '../_positions/table.css';
  import '../toolbar.css';
  import { fit } from '../../ui/fit';
  import type { NearSettings, NearSortKey } from './def';
  import { buildSeries } from './history';
  import NearChart from './NearChart.svelte';
  import { HOURS, nearRows, sortNear } from './rows';

  let { panel, symbol, focused }: PanelProps<'NEAR', NearSettings> = $props();

  const DISTANCE_CHOICES = [1, 2, 5, 10, 15];
  const settings = $derived(panel.settings);
  const coin = $derived(settings.linkedOnly ? symbol : null);

  const near = useResource(
    () => ({
      endpoint: '/api/positions/near_liquidation.json',
      query: { max_distance_pct: settings.maxDistancePct, limit: 1000 },
    }),
    { everyMs: 15_000 },
  );

  const rows = $derived(
    near.data
      ? sortNear(
          nearRows(near.data.data, { side: settings.side, coin }),
          settings.sortKey,
          settings.sortDir,
        )
      : [],
  );

  let activeKey = $state<string | null>(null);
  const activeIndex = $derived(
    Math.max(
      0,
      rows.findIndex((r) => r.key === activeKey),
    ),
  );
  const selected = $derived<PosRow | null>(rows[activeIndex] ?? null);
  const hours = $derived(HOURS[settings.hours]);

  const historyCoin = $derived(selected?.coin ?? null);
  const historySide = $derived(selected?.side ?? null);
  const history = useResource(
    () =>
      historyCoin === null || historySide === null
        ? null
        : {
            endpoint: '/api/position_snapshots',
            query: { symbol: historyCoin, side: historySide, hours, limit: 5000 },
          },
    { everyMs: 60_000 },
  );

  const to = $derived(history.data?.updated ?? clock.now);
  const from = $derived(to - hours * 3_600_000);
  const series = $derived(
    history.data && selected ? buildSeries(history.data.data, selected.address) : null,
  );

  const body = $derived<BodyState>(
    resourceState(near, { what: 'positions near liquidation', isEmpty: () => false, empty: '' }),
  );
  const note = $derived.by(() => {
    if (!near.data || rows.length > 0) return null;
    const n = near.data.data.length;
    if (n === 0) {
      return `No tracked position is within ${settings.maxDistancePct} % of its liquidation price. Positions appear as the server polls tracked wallets; widen the distance to see more.`;
    }
    return `${n === 1 ? 'The one position' : `None of the ${n} positions`} within ${settings.maxDistancePct} % ${n === 1 ? 'does not match' : 'match'} the side or coin filter.`;
  });

  function save(patch: Partial<NearSettings>) {
    workspaces.updateSettings(panel.id, patch);
  }

  const sort = $derived({ key: settings.sortKey, dir: settings.sortDir });
  function sortOn(key: NearSortKey) {
    const next = nextSort(
      sort,
      key,
      key === 'distance' || key === 'coin' || key === 'wallet' ? 'asc' : 'desc',
    );
    save({ sortKey: next.key, sortDir: next.dir });
  }

  // `drop` orders which columns go first when the panel narrows; DIST % and its bar stay longest.
  const columns: {
    key: NearSortKey | null;
    label: string;
    numeric: boolean;
    title?: string;
    drop?: number;
  }[] = [
    { key: 'wallet', label: 'WALLET', numeric: false },
    { key: 'coin', label: 'COIN', numeric: false },
    { key: null, label: 'SIDE', numeric: false },
    { key: 'notional', label: 'NOTIONAL', numeric: true },
    { key: null, label: 'MARK', numeric: true, drop: 1 },
    { key: null, label: 'LIQ PX', numeric: true, title: 'Liquidation price', drop: 3 },
    { key: 'leverage', label: 'LEV ×', numeric: true, title: 'Leverage', drop: 2 },
    {
      key: 'distance',
      label: 'DIST %',
      numeric: true,
      title: 'Distance from mark to liquidation price',
    },
  ];

  let tbody = $state<HTMLTableSectionElement>();
  let notice = $state('');

  async function moveTo(index: number) {
    const row = rows[index];
    if (!row) return;
    activeKey = row.key;
    await tick();
    tbody?.querySelector<HTMLElement>(`tr[data-key="${CSS.escape(row.key)}"]`)?.focus();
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
      activeKey = row.key;
      openWallet(row.address, panel.id);
    } else if (e.key === 's' || e.key === 'S') {
      e.preventDefault();
      activeKey = row.key;
      workspaces.setSymbol(row.coin, panel.id);
    } else if (e.key === 'c' || e.key === 'C') {
      e.preventDefault();
      void copy(row);
    }
  }

  const chartDescription = $derived.by(() => {
    if (!selected || !series) return '';
    const who = `${selected.identity.label ?? shortAddress(selected.address)} ${selected.coin} ${selected.side}`;
    if (series.points.length === 0) return `No snapshots of ${who} in the last ${hours} h.`;
    const now = series.last!;
    const low = series.closest!;
    return `Distance to liquidation of ${who} over the last ${hours} h, ${series.points.length} one-minute snapshots: now ${now.d.toFixed(2)} %, closest ${low.d.toFixed(2)} %. Left and right arrows step through the snapshots.`;
  });
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={near.lastUpdated}
  stale={near.stale}
>
  {#snippet children()}
    <div class="near pcontain">
      <div class="ptoolbar" role="group" aria-label="Near-liquidation filters" {@attach fit}>
        <label>
          <span>WITHIN</span>
          <select
            value={settings.maxDistancePct}
            aria-label="WITHIN percent of liquidation price"
            onchange={(e) => save({ maxDistancePct: Number(e.currentTarget.value) })}
          >
            {#each DISTANCE_CHOICES as choice (choice)}
              <option value={choice}>{choice} %</option>
            {/each}
            {#if !DISTANCE_CHOICES.includes(settings.maxDistancePct)}
              <option value={settings.maxDistancePct}>{settings.maxDistancePct} %</option>
            {/if}
          </select>
        </label>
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
        <button
          type="button"
          aria-pressed={settings.linkedOnly}
          disabled={symbol === null}
          data-fit="2"
          onclick={() => save({ linkedOnly: !settings.linkedOnly })}
        >
          {symbol ?? 'COIN'} ONLY
        </button>
        <span class="count" data-fit={notice ? undefined : 1}>
          <span class="pnotice" role="status">{notice}</span>{#if !notice}{rows.length} SHOWN{/if}
        </span>
      </div>
      {#if note}
        <p class="pempty">{note}</p>
      {:else}
        <div class="scroller">
          <table class="ptable">
            <caption class="visually-hidden">
              Tracked positions within {settings.maxDistancePct} % of liquidation. Arrow keys move between
              rows and chart the focused row below. Enter opens the wallet in a WALLET panel, S sets the
              row's coin for this panel's link group, C copies the address. The bar grows on a log scale
              as the position nears liquidation and is brightest under 0.5 %.
            </caption>
            <colgroup>
              <col class="c-wallet" />
              <col class="c-coin" />
              <col class="c-side" />
              <col class="c-usd" />
              <col class="c-px" data-drop="1" />
              <col class="c-px" data-drop="3" />
              <col class="c-lev" data-drop="2" />
              <col class="c-dist" />
              <col class="c-bar" data-drop="4" />
            </colgroup>
            <thead>
              <tr>
                {#each columns as column (column.label)}
                  {#if column.key}
                    {@const key = column.key}
                    <SortHeader
                      label={column.label}
                      title={column.title}
                      numeric={column.numeric}
                      sort={ariaSort(sort, key)}
                      onsort={() => sortOn(key)}
                      drop={column.drop}
                    />
                  {:else}
                    <th
                      scope="col"
                      class:num={column.numeric}
                      title={column.title}
                      data-drop={column.drop}
                    >
                      {column.label}
                    </th>
                  {/if}
                {/each}
                <th scope="col" data-drop="4">
                  <span class="visually-hidden">Closeness to liquidation</span>
                </th>
              </tr>
            </thead>
            <tbody bind:this={tbody}>
              {#each rows as row, i (row.key)}
                <tr
                  data-key={row.key}
                  tabindex={i === activeIndex ? 0 : -1}
                  data-selected={i === activeIndex ? '' : undefined}
                  class:linked={row.coin === symbol}
                  onclick={() => (activeKey = row.key)}
                  ondblclick={() => openWallet(row.address, panel.id)}
                  onkeydown={(e) => onRowKey(e, row, i)}
                >
                  <td>
                    <WalletCell
                      address={row.address}
                      identity={row.identity}
                      onopen={() => openWallet(row.address, panel.id)}
                    />
                  </td>
                  <td class="coin strong">{row.coin}</td>
                  <td class={row.side === 'long' ? 'up' : 'down'}>
                    {row.side === 'long' ? 'LONG' : 'SHORT'}
                  </td>
                  <td class="num strong">{usd(row.notional)}</td>
                  <td class="num" data-drop="1">{price(row.mark)}</td>
                  <td class="num" data-drop="3">{price(row.liq)}</td>
                  <td class="num" data-drop="2">
                    {row.leverage === null ? '--' : row.leverage.toFixed(1)}
                  </td>
                  <td class="num strong">
                    {row.distance === null ? '--' : row.distance.toFixed(2)}
                  </td>
                  <td class="bar-cell" aria-hidden="true" data-drop="4">
                    <span class="prox-track">
                      <span
                        class="bar"
                        data-heat={proximityStep(row.distance)}
                        style:width="{proximity(row.distance) * 100}%"
                      ></span>
                    </span>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        <section class="history" aria-label="Distance history of the focused row">
          <h3>
            <span>DIST TO LIQ, LAST {hours}H</span>
            {#if selected}
              <span class="who">
                {selected.identity.label ?? shortAddress(selected.address)}
                {selected.coin}
                {selected.side === 'long' ? 'LONG' : 'SHORT'}
              </span>
            {/if}
          </h3>
          {#if !selected}
            <p class="note">Focus a row to chart its distance to liquidation.</p>
          {:else if history.error && !history.data}
            <p class="note">{errorMessage(history.error)}</p>
          {:else if !series}
            <p class="note">Loading the snapshots of {selected.coin}.</p>
          {:else if series.points.length === 0}
            <p class="note">
              No snapshots of this position in the last {hours} h. The server records a position once
              a minute while it is within 15 % of liquidation and worth at least $10K.
            </p>
          {:else}
            <NearChart {series} {from} {to} description={chartDescription} />
            {#if history.data?.truncated && series.points[0]!.t > from + 120_000}
              <p class="note">
                Older snapshots were cut by the server's 5000-row limit; the line starts at the
                oldest one returned.
              </p>
            {/if}
          {/if}
        </section>
      {/if}
    </div>
  {/snippet}
</PanelFrame>

<style>
  .near {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    grid-template-columns: minmax(0, 1fr);
    height: 100%;
    min-width: 0;
  }
  .scroller {
    min-height: 0;
    overflow: auto;
  }
  table {
    min-width: calc(88ch + 16 * var(--space-3) + var(--space-4));
  }
  /* Whole columns go, then the wallet column narrows, before any number leaves the panel. */
  @container (width < calc(88ch + 16 * 6px + 8px)) {
    table {
      min-width: calc(78ch + 14 * 6px + 8px);
    }
    table :global([data-drop='1']) {
      display: none;
    }
  }
  @container (width < calc(78ch + 14 * 6px + 8px)) {
    table {
      min-width: calc(72ch + 12 * 6px + 8px);
    }
    table :global([data-drop='2']) {
      display: none;
    }
  }
  @container (width < calc(72ch + 12 * 6px + 8px)) {
    table {
      min-width: calc(50ch + 10 * 6px + 8px);
    }
    table :global([data-drop='3']) {
      display: none;
    }
    table .c-wallet {
      width: auto;
    }
  }
  @container (width < calc(50ch + 10 * 6px + 8px)) {
    table {
      min-width: calc(42ch + 8 * 6px);
    }
    table :global([data-drop='4']) {
      display: none;
    }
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
    width: calc(8ch + var(--space-4));
  }
  .history {
    min-width: 0;
    border-top: 1px solid var(--rule);
    min-height: calc(112px + 2 * var(--row-h));
  }
  h3 {
    display: flex;
    gap: var(--space-5);
    align-items: center;
    height: var(--row-h);
    padding: 0 var(--space-4);
    color: var(--text-3);
    font-size: var(--fs-2);
    white-space: nowrap;
    overflow: hidden;
  }
  .who {
    color: var(--amber);
  }
  .note {
    padding: var(--space-4);
    color: var(--text-2);
    font-size: var(--fs-2);
    max-width: 72ch;
  }
</style>
