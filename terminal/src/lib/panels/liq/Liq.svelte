<script lang="ts">
  import { onMount } from 'svelte';
  import { stream } from '../../api/stream.svelte';
  import { clock } from '../../data/clock.svelte';
  import { useResource } from '../../data/resource.svelte';
  import { price, usd, utcTime } from '../../format';
  import { flashLinked } from '../../state/flash.svelte';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { PanelProps } from '../define';
  import type { BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import { VENUES, type LiqSettings, type Venue } from './def';
  import { liquidationFeed, type TapeRow } from './feed.svelte';
  import { heatFraction, heatRange, heatStep, maxOf } from './heat';
  import { downNote, nameList, venueFeeds } from './venues';

  let { panel, symbol, focused }: PanelProps<'LIQ', LiqSettings> = $props();

  const MAX_ROWS = 500;
  const MIN_USD_CHOICES = [0, 1_000, 10_000, 100_000, 1_000_000];
  const SHORT: Record<Venue, string> = Object.fromEntries(
    VENUES.map((v) => [v.value, v.short]),
  ) as Record<Venue, string>;

  const settings = $derived(panel.settings);
  const health = useResource(() => ({ endpoint: '/health' }), { everyMs: 10_000 });
  const allFeeds = $derived(venueFeeds(health.data?.feeds ?? null, clock.now));
  const feeds = $derived(allFeeds.filter((v) => settings.venues.includes(v.venue)));
  const downVenues = $derived(
    new Set(allFeeds.filter((v) => v.state === 'down').map((v) => v.venue)),
  );
  const coinFilter = $derived(settings.linkedOnly ? symbol : null);

  function passes(row: TapeRow, s: LiqSettings, coin: string | null): boolean {
    const l = row.liq;
    return (
      l.notional >= s.minUsd && s.venues.includes(l.exchange) && (coin === null || l.coin === coin)
    );
  }

  const rows = $derived.by(() => {
    const out: TapeRow[] = [];
    for (const row of liquidationFeed.rows) {
      if (passes(row, settings, coinFilter)) out.push(row);
      if (out.length === MAX_ROWS) break;
    }
    return out;
  });

  const heat = $derived(
    heatRange(
      settings.minUsd,
      1_000,
      maxOf(rows, (r) => r.liq.notional),
    ),
  );

  onMount(() => {
    const release = liquidationFeed.acquire();
    const offBatch = liquidationFeed.onBatch((added) => {
      for (const row of added) {
        const l = row.liq;
        if (l.notional >= settings.flashUsd && settings.venues.includes(l.exchange)) {
          flashLinked(l.coin);
        }
      }
    });
    return () => {
      offBatch();
      release();
    };
  });

  const body = $derived.by((): BodyState => {
    if (rows.length > 0) return { kind: 'ready' };
    if (liquidationFeed.backfilling && liquidationFeed.rows.length === 0) {
      return { kind: 'loading', what: 'the last hour of liquidations' };
    }
    if (liquidationFeed.backfillError && liquidationFeed.rows.length === 0) {
      return { kind: 'error', message: liquidationFeed.backfillError };
    }
    if (stream.status.phase !== 'open' && liquidationFeed.rows.length === 0) {
      return { kind: 'loading', what: 'the liquidation stream' };
    }
    const live = feeds.filter((v) => v.state !== 'down').map((v) => v.label);
    const narrowed = settings.venues.length < VENUES.length || live.length < feeds.length;
    const scope = [
      coinFilter ? coinFilter : null,
      settings.minUsd > 0 ? `at least ${usd(settings.minUsd)}` : null,
    ]
      .filter(Boolean)
      .join(' ');
    const from =
      settings.venues.length === 0
        ? 'from no venue'
        : narrowed && live.length > 0
          ? `from ${nameList(live)}`
          : null;
    const what = [scope, from].filter(Boolean).join(' ');
    return {
      kind: 'empty',
      message: [
        `No liquidations ${what ? `${what} ` : ''}in the last hour or since the stream opened.`,
        downNote(feeds),
        live.length > 0 ? 'New prints appear here as they happen.' : null,
      ]
        .filter(Boolean)
        .join(' '),
    };
  });

  function save(patch: Partial<LiqSettings>) {
    workspaces.updateSettings(panel.id, patch);
  }

  function toggleVenue(venue: Venue) {
    const on = settings.venues.includes(venue);
    save({ venues: on ? settings.venues.filter((v) => v !== venue) : [...settings.venues, venue] });
  }
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={liquidationFeed.backfilledAt}
>
  {#snippet children()}
    <div class="toolbar" role="group" aria-label="Liquidation filters">
      <label>
        <span>MIN</span>
        <select
          value={settings.minUsd}
          onchange={(e) => save({ minUsd: Number(e.currentTarget.value) })}
          aria-label="Minimum notional"
        >
          {#each MIN_USD_CHOICES as choice (choice)}
            <option value={choice}>{choice === 0 ? 'ALL' : usd(choice)}</option>
          {/each}
          {#if !MIN_USD_CHOICES.includes(settings.minUsd)}
            <option value={settings.minUsd}>{usd(settings.minUsd)}</option>
          {/if}
        </select>
      </label>
      <span class="venues">
        {#each VENUES as venue (venue.value)}
          {@const down = downVenues.has(venue.value)}
          <button
            type="button"
            class:down
            aria-pressed={settings.venues.includes(venue.value)}
            title={down ? `${venue.label}: feed down` : venue.label}
            onclick={() => toggleVenue(venue.value)}
          >
            {venue.short}{#if down}<span class="visually-hidden"> feed down</span>{/if}
          </button>
        {/each}
      </span>
      <button
        type="button"
        aria-pressed={settings.linkedOnly}
        disabled={symbol === null}
        onclick={() => save({ linkedOnly: !settings.linkedOnly })}
      >
        {symbol ?? 'COIN'} ONLY
      </button>
      <span class="count">{rows.length} SHOWN</span>
    </div>
    <table>
      <caption class="visually-hidden">
        Liquidations, newest first. Side is the position that was closed.
      </caption>
      <colgroup>
        <col class="c-time" />
        <col class="c-venue" />
        <col class="c-coin" />
        <col class="c-side" />
        <col class="c-px" />
        <col class="c-usd" />
        <col class="c-bar" />
      </colgroup>
      <thead>
        <tr>
          <th scope="col">TIME UTC</th>
          <th scope="col">VEN</th>
          <th scope="col">COIN</th>
          <th scope="col">SIDE</th>
          <th scope="col" class="num">PRICE</th>
          <th scope="col" class="num">NOTIONAL</th>
          <th scope="col"><span class="visually-hidden">Size on a log scale</span></th>
        </tr>
      </thead>
      <tbody>
        {#each rows as row (row.key)}
          {@const l = row.liq}
          <tr
            class:fresh={row.live && Date.now() - row.arrivedAt < 1_500}
            class:linked={l.coin === symbol}
          >
            <td>{utcTime(l.time)}</td>
            <td>{SHORT[l.exchange]}</td>
            <td class="coin">{l.coin}</td>
            <td class={l.side === 'long' ? 'down' : 'up'}>
              {l.side === 'long' ? 'LONG' : 'SHORT'}
            </td>
            <td class="num">{price(l.px)}</td>
            <td class="num usd">{usd(l.notional)}</td>
            <td class="bar-cell" aria-hidden="true">
              <span
                class="bar"
                data-heat={heatStep(l.notional, heat)}
                style:width="{Math.max(2, heatFraction(l.notional, heat) * 100)}%"
              ></span>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/snippet}
</PanelFrame>

<style>
  .toolbar {
    position: sticky;
    top: 0;
    z-index: 1;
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
  .venues {
    display: flex;
    gap: var(--space-1);
  }
  .toolbar button {
    position: relative;
    height: calc(var(--bar-h) - 6px);
    padding: 0 var(--space-3);
    background: transparent;
    border: 1px solid var(--rule-strong);
    color: var(--text-3);
  }
  .toolbar button::after {
    content: '';
    position: absolute;
    inset: -4px 0;
  }
  .toolbar button[aria-pressed='true'] {
    border-color: var(--amber);
    background: var(--amber-wash);
    color: var(--amber);
  }
  .toolbar button.down {
    text-decoration: line-through;
  }
  .toolbar button:hover:not(:disabled) {
    color: var(--text);
  }
  .toolbar button:disabled {
    opacity: 0.5;
  }
  .count {
    margin-left: auto;
    color: var(--text-3);
  }

  table {
    width: 100%;
    min-width: calc(51ch + 14 * var(--space-3) + 8ch);
    table-layout: fixed;
  }
  .c-time {
    width: calc(8ch + 2 * var(--space-3));
  }
  .c-venue {
    width: calc(3ch + 2 * var(--space-3));
  }
  .c-coin {
    width: calc(9ch + 2 * var(--space-3));
  }
  .c-side {
    width: calc(5ch + 2 * var(--space-3));
  }
  .c-px {
    width: calc(10ch + 2 * var(--space-3));
  }
  .c-usd {
    width: calc(8ch + 2 * var(--space-3));
  }
  th {
    position: sticky;
    top: var(--bar-h);
    background: var(--panel);
    color: var(--text-3);
    font-weight: 400;
    font-size: var(--fs-2);
    text-align: left;
    padding: 0 var(--space-3);
    height: var(--row-h);
    border-bottom: 1px solid var(--rule);
  }
  td {
    height: var(--row-h);
    padding: 0 var(--space-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-2);
  }
  .num {
    text-align: right;
  }
  .coin,
  .usd {
    color: var(--text);
    font-weight: 700;
  }
  tr.linked .coin {
    color: var(--amber);
  }
  tr.fresh {
    animation: print 1.4s ease-out;
  }
  @keyframes print {
    from {
      background: var(--amber-wash);
    }
    to {
      background: transparent;
    }
  }
  .bar-cell {
    padding-right: var(--space-4);
  }
  .bar {
    display: block;
    height: 8px;
  }
  .bar[data-heat='1'] {
    background: var(--heat-1);
  }
  .bar[data-heat='2'] {
    background: var(--heat-2);
  }
  .bar[data-heat='3'] {
    background: var(--heat-3);
  }
  .bar[data-heat='4'] {
    background: var(--heat-4);
  }
  .bar[data-heat='5'] {
    background: var(--heat-5);
  }
  .bar[data-heat='6'] {
    background: var(--heat-6);
  }
</style>
