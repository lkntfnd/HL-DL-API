<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { stream } from '../../api/stream.svelte';
  import { price, signedSize, usd, utcTime } from '../../format';
  import { flashLinked } from '../../state/flash.svelte';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { PanelProps } from '../define';
  import type { BodyState } from '../frame';
  import { heatFraction, heatRange, heatStep, maxOf } from '../liq/heat';
  import PanelFrame from '../PanelFrame.svelte';
  import type { FeedRow } from '../_positions/feed.svelte';
  import { openWallet } from '../../command/open-wallet';
  import { COPY_BLOCKED_NOTICE, copyText } from '../_positions/clipboard';
  import { rowTarget } from '../_positions/table';
  import WalletCell from '../_positions/WalletCell.svelte';
  import '../_positions/table.css';
  import '../toolbar.css';
  import { fit } from '../../ui/fit';
  import {
    CHANGE_KINDS,
    describeChange,
    passes,
    type ChangeKind,
    type PositionChange,
  } from './changes';
  import { TAG_FILTERS, type ChgSettings, type TagFilter } from './def';
  import { changeFeed } from './feed.svelte';

  let { panel, symbol, focused }: PanelProps<'CHG', ChgSettings> = $props();

  type Row = FeedRow<PositionChange>;

  const MAX_ROWS = 500;
  const MIN_USD_CHOICES = [0, 10_000, 50_000, 250_000, 1_000_000];
  const settings = $derived(panel.settings);
  const coin = $derived(settings.linkedOnly ? symbol : null);

  const rows = $derived.by(() => {
    const filter = { ...settings, coin };
    const out: Row[] = [];
    for (const row of changeFeed.rows) {
      if (passes(row.event, changeFeed.identity(row.event.address), filter)) out.push(row);
      if (out.length === MAX_ROWS) break;
    }
    return out;
  });

  const heat = $derived(
    heatRange(
      settings.minUsd,
      10_000,
      maxOf(rows, (r) => r.event.delta_usd),
    ),
  );

  onMount(() => {
    const release = changeFeed.acquire();
    const offBatch = changeFeed.onBatch((added) => {
      for (const row of added) {
        const c = row.event;
        if (c.delta_usd >= settings.flashUsd && settings.kinds.includes(c.kind))
          flashLinked(c.coin);
      }
    });
    return () => {
      offBatch();
      release();
    };
  });

  const note = $derived.by(() => {
    if (rows.length > 0 || changeFeed.rows.length === 0) return null;
    const scope = [
      coin,
      settings.minUsd > 0 ? `of at least ${usd(settings.minUsd)}` : null,
      settings.kinds.length < CHANGE_KINDS.length
        ? `of kind ${settings.kinds.join(', ') || 'none'}`
        : null,
      settings.tags.length > 0 ? `by ${settings.tags.join(' or ')} wallets` : null,
    ].filter(Boolean);
    return `No position changes ${scope.join(' ')} in the last 24 hours. Tags are known for wallets seen in the history; a new wallet's tags show after the next refresh.`;
  });

  const body = $derived.by((): BodyState => {
    if (rows.length > 0) return { kind: 'ready' };
    const total = changeFeed.rows.length;
    if (changeFeed.backfilling && changeFeed.backfilledAt === null && total === 0) {
      return { kind: 'loading', what: 'the last 24 hours of position changes' };
    }
    if (changeFeed.backfillError && total === 0) {
      return { kind: 'error', message: changeFeed.backfillError };
    }
    if (stream.status.phase !== 'open' && total === 0 && changeFeed.backfilledAt === null) {
      return { kind: 'loading', what: 'the position stream' };
    }
    if (total === 0) {
      return {
        kind: 'warming',
        message:
          'No position changes yet. The server compares each tracked wallet with its previous poll, so the first poll of a wallet is only a baseline. Changes appear from the second poll on, a few minutes after startup.',
      };
    }
    return { kind: 'ready' };
  });

  function save(patch: Partial<ChgSettings>) {
    workspaces.updateSettings(panel.id, patch);
  }

  function toggleKind(kind: ChangeKind) {
    const on = settings.kinds.includes(kind);
    save({ kinds: on ? settings.kinds.filter((k) => k !== kind) : [...settings.kinds, kind] });
  }

  function toggleTag(tag: TagFilter) {
    const on = settings.tags.includes(tag);
    save({ tags: on ? settings.tags.filter((t) => t !== tag) : [...settings.tags, tag] });
  }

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

  function open(row: Row) {
    activeKey = row.key;
    openWallet(row.event.address, panel.id);
  }

  async function copy(row: Row) {
    notice = (await copyText(row.event.address)) ? 'ADDRESS COPIED' : COPY_BLOCKED_NOTICE;
    setTimeout(() => (notice = ''), 1_500);
  }

  function onRowKey(e: KeyboardEvent, row: Row, index: number) {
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
      activeKey = row.key;
      workspaces.setSymbol(row.event.coin, panel.id);
    } else if (e.key === 'c' || e.key === 'C') {
      e.preventDefault();
      void copy(row);
    }
  }
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={changeFeed.backfilledAt}
>
  {#snippet children()}
    <div class="pcontain">
      <div class="ptoolbar" role="group" aria-label="Position change filters" {@attach fit}>
        <label>
          <span>MIN</span>
          <select
            value={settings.minUsd}
            aria-label="Minimum change in USD"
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
        <span class="group" role="group" aria-label="Change kinds">
          {#each CHANGE_KINDS as kind (kind.value)}
            <button
              type="button"
              aria-pressed={settings.kinds.includes(kind.value)}
              title={kind.label}
              onclick={() => toggleKind(kind.value)}
            >
              {kind.short}
            </button>
          {/each}
        </span>
        <span class="group" role="group" aria-label="Wallet tags" data-fit="3">
          {#each TAG_FILTERS as tag (tag.value)}
            <button
              type="button"
              aria-pressed={settings.tags.includes(tag.value)}
              title="Only {tag.label.toLowerCase()} wallets"
              onclick={() => toggleTag(tag.value)}
            >
              {tag.short}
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
        <table class="ptable" style:--ptable-top="var(--bar-h)">
          <caption class="visually-hidden">
            Position changes of tracked wallets, newest first. Size change is signed: positive buys,
            negative sells. Arrow keys move between rows. Enter opens the wallet in a WALLET panel,
            S sets the row's coin for this panel's link group, C copies the address.
          </caption>
          <colgroup>
            <col class="c-time drop3" />
            <col class="c-wallet" />
            <col class="c-coin" />
            <col class="c-kind" />
            <col class="c-side" />
            <col class="c-size drop2" />
            <col class="c-usd" />
            <col class="c-px drop1" />
            <col />
          </colgroup>
          <thead>
            <tr>
              <th scope="col" class="drop3">TIME UTC</th>
              <th scope="col">WALLET</th>
              <th scope="col">COIN</th>
              <th scope="col">CHANGE</th>
              <th scope="col">SIDE</th>
              <th scope="col" class="num drop2">SIZE CHG</th>
              <th scope="col" class="num">NOTIONAL</th>
              <th scope="col" class="num drop1">PRICE</th>
              <th scope="col"><span class="visually-hidden">Change size on a log scale</span></th>
            </tr>
          </thead>
          <tbody bind:this={tbody}>
            {#each rows as row, i (row.key)}
              {@const c = row.event}
              {@const view = describeChange(c)}
              <tr
                data-key={row.key}
                tabindex={i === activeIndex ? 0 : -1}
                data-selected={row.key === activeKey ? '' : undefined}
                class:fresh={row.live && Date.now() - row.arrivedAt < 1_500}
                class:linked={c.coin === symbol}
                onclick={() => open(row)}
                onkeydown={(e) => onRowKey(e, row, i)}
              >
                <td class="drop3">{utcTime(c.time)}</td>
                <td>
                  <WalletCell address={c.address} identity={changeFeed.identity(c.address)} />
                </td>
                <td class="coin strong">{c.coin}</td>
                <td class="strong">{view.word}</td>
                <td class={view.side === 'LONG' ? 'up' : view.side === 'SHORT' ? 'down' : ''}>
                  {view.side ?? '--'}
                </td>
                <td class="num drop2 {view.tone}">{signedSize(view.delta)}</td>
                <td class="num strong">{usd(c.delta_usd)}</td>
                <td class="num drop1">{price(c.px)}</td>
                <td class="bar-cell" aria-hidden="true">
                  <span
                    class="bar"
                    data-heat={heatStep(c.delta_usd, heat)}
                    style:width="{Math.max(2, heatFraction(c.delta_usd, heat) * 100)}%"
                  ></span>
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
    min-width: calc(80ch + 18 * var(--space-3) + 8ch);
  }
  /* Whole columns go before any number is clipped at the panel edge. */
  @container (width < calc(88ch + 108px)) {
    table {
      min-width: calc(78ch + 96px);
    }
    .drop1 {
      display: none;
    }
  }
  @container (width < calc(78ch + 96px)) {
    table {
      min-width: calc(68ch + 84px);
    }
    .drop2 {
      display: none;
    }
  }
  @container (width < calc(68ch + 84px)) {
    table {
      min-width: calc(60ch + 72px);
    }
    .drop3 {
      display: none;
    }
  }
  .c-time {
    width: calc(8ch + 2 * var(--space-3));
  }
  .c-wallet {
    width: calc(24ch + 2 * var(--space-3));
  }
  .c-coin {
    width: calc(9ch + 2 * var(--space-3));
  }
  .c-kind {
    width: calc(9ch + 2 * var(--space-3));
  }
  .c-side {
    width: calc(5ch + 2 * var(--space-3));
  }
  .c-size {
    width: calc(10ch + 2 * var(--space-3));
  }
  .c-usd {
    width: calc(8ch + 2 * var(--space-3));
  }
  .c-px {
    width: calc(10ch + 2 * var(--space-3));
  }
</style>
