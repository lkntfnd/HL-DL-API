<script lang="ts">
  import { onMount } from 'svelte';
  import { stream } from '../../api/stream.svelte';
  import { useResource } from '../../data/resource.svelte';
  import { signedUsd, usd, utcTime } from '../../format';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import Icon from '../../ui/Icon.svelte';
  import { rowKeydown } from '../_misc/nav';
  import Tabs from '../_misc/Tabs.svelte';
  import '../_misc/table.css';
  import type { PanelProps } from '../define';
  import { resourceState, type BodyState } from '../frame';
  import PanelFrame from '../PanelFrame.svelte';
  import type { PolySettings, PolyTab } from './def';
  import { polyFeed } from './feed.svelte';
  import { nextSort, sortLeaders, type LeaderKey, type SortDir } from './leaders';
  import { cents, filterFills, impliedPercent, shortWallet, traderLabel } from './tape';
  import { heatFraction, heatRange, heatStep, maxOf } from '../liq/heat';

  let { panel, symbol, focused }: PanelProps<'POLY', PolySettings> = $props();

  const MAX_ROWS = 500;
  const MIN_USD_CHOICES = [0, 1_000, 5_000, 10_000, 50_000, 100_000, 500_000];
  const TABS = [
    { id: 'tape', label: 'TAPE' },
    { id: 'leaders', label: 'LEADERBOARD' },
  ] as const;

  const settings = $derived(panel.settings);
  const tab = $derived<PolyTab>(settings.tab === 'leaders' ? 'leaders' : 'tape');
  let query = $state('');

  onMount(() => polyFeed.acquire());

  const rows = $derived(filterFills(polyFeed.rows, { minUsd: settings.minUsd, query }, MAX_ROWS));
  const heat = $derived(
    heatRange(
      settings.minUsd,
      1_000,
      maxOf(rows, (r) => r.trade.usd),
    ),
  );

  const leaders = useResource(
    () => (tab === 'leaders' ? { endpoint: '/api/poly/profitable-traders' } : null),
    {
      everyMs: 60_000,
    },
  );
  const health = useResource(
    () =>
      tab === 'tape' && polyFeed.rows.length === 0 && !polyFeed.backfilling
        ? { endpoint: '/api/poly/health' }
        : null,
    { everyMs: 30_000 },
  );

  let sort = $state<{ key: LeaderKey; dir: SortDir }>({ key: 'rank', dir: 'asc' });
  const sortedLeaders = $derived(sortLeaders(leaders.data?.data ?? [], sort.key, sort.dir));

  const tapeBody = $derived.by((): BodyState => {
    if (rows.length > 0) return { kind: 'ready' };
    const all = polyFeed.rows.length;
    if (all === 0) {
      if (polyFeed.backfilling) return { kind: 'loading', what: 'recent Polymarket fills' };
      if (polyFeed.backfillError) return { kind: 'error', message: polyFeed.backfillError };
      if (stream.status.phase !== 'open') return { kind: 'loading', what: 'the Polymarket stream' };
      if (health.data?.status === 'disabled') {
        return { kind: 'empty', message: 'The Polymarket feed is switched off on this server.' };
      }
      if (health.data?.status === 'degraded') {
        return {
          kind: 'warming',
          message:
            'The Polymarket feeds are degraded or still connecting. Fills appear once they report.',
        };
      }
    }
    const scope = [
      query.trim() !== '' ? `matching "${query.trim()}"` : null,
      settings.minUsd > 0 ? `of at least ${usd(settings.minUsd)}` : null,
    ]
      .filter(Boolean)
      .join(' ');
    return {
      kind: 'empty',
      message: `No Polymarket fills ${scope ? `${scope} ` : ''}yet. New fills appear here as they print.`,
    };
  });

  const leadersBody = $derived(
    resourceState(leaders, {
      what: 'the Polymarket leaderboard',
      isEmpty: (d) => d.data.length === 0,
      empty: 'The leaderboard is empty. The server fills it after its first Polymarket poll.',
    }),
  );

  const body = $derived(tab === 'tape' ? tapeBody : leadersBody);

  function setTab(id: string) {
    workspaces.updateSettings(panel.id, { tab: id === 'leaders' ? 'leaders' : 'tape' });
  }

  const LEADER_COLS: { key: LeaderKey; label: string; num: boolean }[] = [
    { key: 'rank', label: 'RANK', num: true },
    { key: 'name', label: 'TRADER', num: false },
    { key: 'pnl', label: 'PNL USD', num: true },
    { key: 'volume', label: 'VOLUME USD', num: true },
  ];

  function ariaSort(key: LeaderKey): 'ascending' | 'descending' | 'none' {
    if (sort.key !== key) return 'none';
    return sort.dir === 'asc' ? 'ascending' : 'descending';
  }

  let activeKey = $state<string | null>(null);
  const activeIndex = $derived(
    Math.max(
      0,
      rows.findIndex((r) => r.key === activeKey),
    ),
  );
  let activeLeader = $state<string | null>(null);
  const activeLeaderIndex = $derived(
    Math.max(
      0,
      sortedLeaders.findIndex((r) => r.wallet === activeLeader),
    ),
  );
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={tab === 'tape' ? polyFeed.backfilledAt : leaders.lastUpdated}
  stale={tab === 'leaders' && leaders.stale}
>
  {#snippet controls()}
    <Tabs
      label="Polymarket views"
      idPrefix="poly-{panel.id}"
      tabs={TABS}
      value={tab}
      onselect={setTab}
    />
  {/snippet}
  {#snippet children()}
    <div id="poly-{panel.id}-panel" role="tabpanel" aria-labelledby="poly-{panel.id}-tab-{tab}">
      {#if tab === 'tape'}
        <div class="toolbar" role="group" aria-label="Polymarket filters">
          <label>
            <span>MIN</span>
            <select
              value={settings.minUsd}
              onchange={(e) =>
                workspaces.updateSettings(panel.id, { minUsd: Number(e.currentTarget.value) })}
              aria-label="Minimum fill size"
            >
              {#each MIN_USD_CHOICES as choice (choice)}
                <option value={choice}>{choice === 0 ? 'ALL' : usd(choice)}</option>
              {/each}
              {#if !MIN_USD_CHOICES.includes(settings.minUsd)}
                <option value={settings.minUsd}>{usd(settings.minUsd)}</option>
              {/if}
            </select>
          </label>
          <label class="search">
            <span>FIND</span>
            <input
              type="search"
              bind:value={query}
              placeholder="market, outcome, trader"
              aria-label="FIND markets, outcomes and traders"
              maxlength="80"
              autocomplete="off"
              spellcheck="false"
            />
          </label>
          <span class="count">{rows.length} SHOWN</span>
        </div>
        <table class="misc-table tape" style:--head-top="var(--bar-h)">
          <caption class="visually-hidden">
            Large Polymarket fills, newest first. Price is the cost of one outcome share in cents,
            which is also its implied probability.
          </caption>
          <colgroup>
            <col class="c-time" />
            <col class="c-side" />
            <col />
            <col class="c-outcome" />
            <col class="c-px" />
            <col class="c-px" />
            <col class="c-usd" />
            <col class="c-bar" />
            <col class="c-trader" />
          </colgroup>
          <thead>
            <tr>
              <th scope="col">TIME UTC</th>
              <th scope="col">SIDE</th>
              <th scope="col">MARKET</th>
              <th scope="col">OUTCOME</th>
              <th scope="col" class="num">PRICE ¢</th>
              <th scope="col" class="num">IMPL %</th>
              <th scope="col" class="num">SIZE USD</th>
              <th scope="col"><span class="visually-hidden">Size on a log scale</span></th>
              <th scope="col">TRADER</th>
            </tr>
          </thead>
          <tbody>
            {#each rows as row, i (row.key)}
              {@const t = row.trade}
              <tr
                class:fresh={row.live && Date.now() - row.arrivedAt < 1_500}
                tabindex={i === activeIndex ? 0 : -1}
                onfocus={() => (activeKey = row.key)}
                onkeydown={rowKeydown}
              >
                <td>{utcTime(t.time)}</td>
                <td class={t.side === 'buy' ? 'up' : 'down'}>
                  {t.side === 'buy' ? 'BUY' : 'SELL'}
                </td>
                <td class="market" title={t.market}>{t.market}</td>
                <td title={t.outcome}>{t.outcome}</td>
                <td class="num">{cents(t.price)}</td>
                <td class="num">{impliedPercent(t.price)}</td>
                <td class="num strong">{usd(t.usd)}</td>
                <td class="bar-cell" aria-hidden="true">
                  <span
                    class="bar"
                    data-heat={heatStep(t.usd, heat)}
                    style:width="{Math.max(2, heatFraction(t.usd, heat) * 100)}%"
                  ></span>
                </td>
                <td title={t.wallet}>{traderLabel(t)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {:else}
        <table class="misc-table leaders">
          <caption class="visually-hidden">
            Most profitable Polymarket traders. Column headers sort the table.
          </caption>
          <colgroup>
            <col class="c-rank" />
            <col />
            <col class="c-money" />
            <col class="c-money" />
          </colgroup>
          <thead>
            <tr>
              {#each LEADER_COLS as col (col.key)}
                <th scope="col" class="sortable" class:num={col.num} aria-sort={ariaSort(col.key)}>
                  <button type="button" onclick={() => (sort = nextSort(sort, col.key))}>
                    {#if sort.key === col.key}
                      <Icon name={sort.dir === 'asc' ? 'sort-asc' : 'sort-desc'} />
                    {/if}
                    <span>{col.label}</span>
                  </button>
                </th>
              {/each}
            </tr>
          </thead>
          <tbody>
            {#each sortedLeaders as row, i (row.wallet)}
              <tr
                tabindex={i === activeLeaderIndex ? 0 : -1}
                onfocus={() => (activeLeader = row.wallet)}
                onkeydown={rowKeydown}
              >
                <td class="num">{row.rank}</td>
                <td class="strong" title={row.wallet}>
                  {row.name?.trim() || shortWallet(row.wallet)}
                </td>
                <td class="num {row.pnl < 0 ? 'down' : 'up'}">{signedUsd(row.pnl)}</td>
                <td class="num">{usd(row.volume)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
    </div>
  {/snippet}
</PanelFrame>

<style>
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
  select,
  input {
    height: calc(var(--bar-h) - 6px);
    padding: 0 var(--space-2);
    background: var(--ground);
    border: 1px solid var(--rule-strong);
    color: var(--text);
  }
  input {
    width: 24ch;
  }
  .count {
    margin-left: auto;
    color: var(--text-3);
  }

  .tape {
    min-width: calc(68ch + 24 * var(--space-3) + 8ch);
  }
  .c-time {
    width: calc(8ch + 2 * var(--space-3));
  }
  .c-side {
    width: calc(4ch + 2 * var(--space-3));
  }
  .c-outcome {
    width: calc(8ch + 2 * var(--space-3));
  }
  .c-px {
    width: calc(7ch + 2 * var(--space-3));
  }
  .c-usd {
    width: calc(9ch + 2 * var(--space-3));
  }
  .c-bar {
    width: 8ch;
  }
  .c-trader {
    width: calc(14ch + 2 * var(--space-3));
  }
  .c-rank {
    width: calc(6ch + 2 * var(--space-3));
  }
  .c-money {
    width: calc(14ch + 2 * var(--space-3));
  }
  .market {
    color: var(--text);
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
