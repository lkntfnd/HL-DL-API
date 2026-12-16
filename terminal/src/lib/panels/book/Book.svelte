<script lang="ts">
  import { tick } from 'svelte';
  import { useResource } from '../../data/resource.svelte';
  import { price, size } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { PanelProps } from '../define';
  import { resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import { Visibility } from '../_market/visible.svelte';
  import {
    aggregate,
    baseTick,
    GROUPINGS,
    parseBook,
    tickFormat,
    topOfBook,
    withCum,
    type Grouping,
    type LadderRow,
  } from './book';
  import type { BookSettings } from './def';

  let { panel, symbol, focused }: PanelProps<'BOOK', BookSettings> = $props();

  // The server caches l2Book for 1 s and each upstream call costs this key 2 weight.
  const POLL_MS = 2_000;

  const visibility = new Visibility();
  const grouping = $derived<Grouping>(
    (GROUPINGS as readonly string[]).includes(panel.settings.grouping)
      ? panel.settings.grouping
      : '1',
  );

  const book = useResource(
    () =>
      symbol === null || !visibility.visible
        ? null
        : { endpoint: '/api/orderbook/{coin}', path: { coin: symbol } },
    { everyMs: POLL_MS, parse: parseBook },
  );

  const base = $derived(book.data ? baseTick(book.data) : null);
  const step = $derived(base === null ? null : base * Number(grouping));
  const top = $derived(book.data ? topOfBook(book.data) : null);
  const fmtBase = $derived(tickFormat(base ?? 1));
  const fmtStep = $derived(tickFormat(step ?? 1));
  const asks = $derived(
    book.data && step !== null ? withCum(aggregate(book.data.asks, step, 'ask')) : [],
  );
  const bids = $derived(
    book.data && step !== null ? withCum(aggregate(book.data.bids, step, 'bid')) : [],
  );
  const maxCum = $derived(
    Math.max(asks[asks.length - 1]?.cum ?? 0, bids[bids.length - 1]?.cum ?? 0),
  );
  const asksTopDown = $derived([...asks].reverse());

  const body = $derived.by((): BodyState => {
    if (symbol === null) return { kind: 'no-symbol' };
    return resourceState(book, {
      what: `the ${symbol} order book`,
      isEmpty: (b) => b.bids.length === 0 && b.asks.length === 0,
      empty: `Hyperliquid returned an empty ${symbol} book.`,
    });
  });

  let scroller = $state<HTMLElement>();
  let spreadRow = $state<HTMLElement>();
  let centeredFor = $state<string | null>(null);

  $effect(() => {
    const key = `${symbol}|${grouping}`;
    if (!scroller || !spreadRow || centeredFor === key || !book.data) return;
    centeredFor = key;
    void tick().then(() => {
      if (!scroller || !spreadRow) return;
      scroller.scrollTop =
        spreadRow.offsetTop - (scroller.clientHeight - spreadRow.offsetHeight) / 2;
    });
  });

  function depth(row: LadderRow): string {
    return `${maxCum > 0 ? Math.max(1, (row.cum / maxCum) * 100) : 0}%`;
  }
</script>

<div class="host" {@attach visibility.attach}>
  <PanelFrame
    panel={panel as PanelInstance}
    {symbol}
    {focused}
    {body}
    updated={book.lastUpdated}
    stale={book.stale}
  >
    {#snippet controls()}
      {#if top}
        <span class="quote"><b>MID</b>{price(top.mid)}</span>
        <span class="quote"><b>SPR</b>{fmtBase(top.spread)}</span>
      {/if}
    {/snippet}
    {#snippet children()}
      <div class="ladder" bind:this={scroller}>
        <div class="toolbar">
          <label>
            <span>GROUP</span>
            <select
              value={grouping}
              onchange={(e) =>
                workspaces.updateSettings(panel.id, {
                  grouping: e.currentTarget.value as Grouping,
                })}
            >
              {#each GROUPINGS as g (g)}
                <option value={g}>{base === null ? `× ${g}` : fmtBase(base * Number(g))}</option>
              {/each}
            </select>
          </label>
          <span class="count">{asks.length} ASK / {bids.length} BID LEVELS</span>
        </div>
        <table>
          <caption class="visually-hidden">
            {symbol} order book. Asks above the spread, highest price first; bids below, best price first.
            Total is the size from the touch to that level.
          </caption>
          <colgroup>
            <col class="c-px" />
            <col class="c-sz" />
            <col class="c-sz" />
            <col />
          </colgroup>
          <thead>
            <tr>
              <th scope="col" class="num">PRICE</th>
              <th scope="col" class="num">SIZE {symbol}</th>
              <th scope="col" class="num">TOTAL {symbol}</th>
              <th scope="col"><span class="visually-hidden">Depth to this level</span></th>
            </tr>
          </thead>
          <tbody>
            {#each asksTopDown as row (row.px)}
              <tr>
                <th scope="row" class="num ask">{fmtStep(row.px)}</th>
                <td class="num">{size(row.sz)}</td>
                <td class="num dim">{size(row.cum)}</td>
                <td class="bar-cell" aria-hidden="true">
                  <span class="bar ask" style:width={depth(row)}></span>
                </td>
              </tr>
            {/each}
          </tbody>
          <tbody>
            <tr class="spread" bind:this={spreadRow}>
              <th scope="row" class="num">{top ? price(top.mid) : '--'}</th>
              <td colspan="3">
                {#if top}
                  SPREAD {fmtBase(top.spread)} · {top.bps.toFixed(2)} bp
                {:else}
                  One side of the book is empty
                {/if}
              </td>
            </tr>
          </tbody>
          <tbody>
            {#each bids as row (row.px)}
              <tr>
                <th scope="row" class="num bid">{fmtStep(row.px)}</th>
                <td class="num">{size(row.sz)}</td>
                <td class="num dim">{size(row.cum)}</td>
                <td class="bar-cell" aria-hidden="true">
                  <span class="bar bid" style:width={depth(row)}></span>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/snippet}
  </PanelFrame>
</div>

<style>
  .host {
    display: flex;
    flex: 1 1 auto;
    min-width: 0;
    min-height: 0;
  }
  .quote b {
    margin-right: var(--space-2);
    font-weight: 400;
  }
  .quote {
    font-weight: 700;
  }
  .toolbar {
    position: sticky;
    top: 0;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: var(--space-5);
    height: var(--bar-h);
    padding: 0 var(--space-4);
    background: var(--panel);
    border-bottom: 1px solid var(--rule);
    color: var(--text-2);
    font-size: var(--fs-2);
    white-space: nowrap;
  }
  .toolbar label {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  select {
    height: calc(var(--bar-h) - 6px);
    padding: 0 var(--space-2);
    background: var(--ground);
    border: 1px solid var(--rule-strong);
    color: var(--text);
  }
  .count {
    margin-left: auto;
    color: var(--text-3);
  }
  .ladder {
    height: 100%;
    overflow: auto;
  }
  table {
    width: 100%;
    min-width: calc(32ch + 8 * var(--space-3));
    table-layout: fixed;
  }
  .c-px {
    width: calc(11ch + 2 * var(--space-3));
  }
  .c-sz {
    width: calc(9ch + 2 * var(--space-3));
  }
  thead th {
    position: sticky;
    top: var(--bar-h);
    z-index: 1;
    height: var(--row-h);
    padding: 0 var(--space-3);
    background: var(--panel);
    border-bottom: 1px solid var(--rule);
    color: var(--text-3);
    font-weight: 400;
    font-size: var(--fs-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  td,
  tbody th {
    height: var(--row-h);
    padding: 0 var(--space-3);
    white-space: nowrap;
    overflow: hidden;
    color: var(--text);
    font-weight: 400;
  }
  .num {
    text-align: right;
  }
  .dim {
    color: var(--text-2);
  }
  .ask {
    color: var(--down);
  }
  .bid {
    color: var(--up);
  }
  .spread th,
  .spread td {
    border-top: 1px solid var(--rule);
    border-bottom: 1px solid var(--rule);
    color: var(--amber);
    font-size: var(--fs-2);
  }
  .spread th {
    font-weight: 700;
  }
  .bar-cell {
    padding-right: var(--space-4);
  }
  .bar {
    display: block;
    height: 8px;
  }
  .bar.ask {
    background: var(--down);
  }
  .bar.bid {
    background: var(--up);
  }
</style>
