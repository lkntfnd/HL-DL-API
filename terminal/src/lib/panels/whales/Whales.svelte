<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { stream } from '../../api/stream.svelte';
  import { price, size, usd, utcTime } from '../../format';
  import { flashLinked } from '../../state/flash.svelte';
  import type { PanelInstance } from '../../state/workspace';
  import { workspaces } from '../../state/workspaces.svelte';
  import type { PanelProps } from '../define';
  import type { BodyState } from '../frame';
  import { heatFraction, heatRange, heatStep, maxOf } from '../liq/heat';
  import PanelFrame from '../PanelFrame.svelte';
  import type { FeedRow } from '../_positions/feed.svelte';
  import { openWallet } from '../../command/open-wallet';
  import { rowTarget } from '../_positions/table';
  import WalletCell from '../_positions/WalletCell.svelte';
  import '../_positions/table.css';
  import '../toolbar.css';
  import { fit } from '../../ui/fit';
  import type { WhalesSettings } from './def';
  import { whaleFeed } from './feed.svelte';
  import { passesTrade, type Trade } from './trades';

  let { panel, symbol, focused }: PanelProps<'WHALES', WhalesSettings> = $props();

  type Row = FeedRow<Trade>;

  const MAX_ROWS = 500;
  const MIN_USD_CHOICES = [0, 25_000, 100_000, 250_000, 1_000_000];
  const settings = $derived(panel.settings);
  const coin = $derived(settings.linkedOnly ? symbol : null);

  const rows = $derived.by(() => {
    const filter = { minUsd: settings.minUsd, coin };
    const out: Row[] = [];
    for (const row of whaleFeed.rows) {
      if (passesTrade(row.event, filter)) out.push(row);
      if (out.length === MAX_ROWS) break;
    }
    return out;
  });
  const heat = $derived(
    heatRange(
      settings.minUsd,
      25_000,
      maxOf(rows, (r) => r.event.notional),
    ),
  );

  onMount(() => {
    const release = whaleFeed.acquire();
    const offBatch = whaleFeed.onBatch((added) => {
      for (const row of added) {
        if (row.event.notional >= settings.flashUsd) flashLinked(row.event.coin);
      }
    });
    return () => {
      offBatch();
      release();
    };
  });

  const note = $derived.by(() => {
    if (rows.length > 0 || whaleFeed.rows.length === 0) return null;
    const scope = [coin, settings.minUsd > 0 ? `of at least ${usd(settings.minUsd)}` : null]
      .filter(Boolean)
      .join(' ');
    return `No whale trades ${scope} in the last 24 hours or since the stream opened. New prints appear here as they happen.`;
  });

  const body = $derived.by((): BodyState => {
    if (rows.length > 0) return { kind: 'ready' };
    const total = whaleFeed.rows.length;
    if (whaleFeed.backfilling && whaleFeed.backfilledAt === null && total === 0) {
      return { kind: 'loading', what: 'the last 24 hours of whale trades' };
    }
    if (whaleFeed.backfillError && total === 0) {
      return { kind: 'error', message: whaleFeed.backfillError };
    }
    if (stream.status.phase !== 'open' && total === 0 && whaleFeed.backfilledAt === null) {
      return { kind: 'loading', what: 'the trade stream' };
    }
    if (total > 0) return { kind: 'ready' };
    return {
      kind: 'empty',
      message:
        'No whale trades in the last 24 hours or since the stream opened. New prints appear here as they happen.',
    };
  });

  function save(patch: Partial<WhalesSettings>) {
    workspaces.updateSettings(panel.id, patch);
  }

  let activeKey = $state<string | null>(null);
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

  function setCoin(row: Row) {
    activeKey = row.key;
    workspaces.setSymbol(row.event.coin, panel.id);
  }

  function open(row: Row, address: string | undefined) {
    activeKey = row.key;
    if (address) openWallet(address, panel.id);
  }

  function onRowKey(e: KeyboardEvent, row: Row, index: number) {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const target = rowTarget(e.key, index, rows.length);
    const key = e.key.toLowerCase();
    if (target !== null) {
      e.preventDefault();
      void moveTo(target);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      setCoin(row);
    } else if (key === 'b' || key === 's') {
      e.preventDefault();
      open(row, key === 'b' ? row.event.buyer : row.event.seller);
    }
  }
</script>

<PanelFrame
  panel={panel as PanelInstance}
  {symbol}
  {focused}
  {body}
  updated={whaleFeed.backfilledAt}
>
  {#snippet children()}
    <div class="pcontain">
      <div class="ptoolbar" role="group" aria-label="Whale trade filters" {@attach fit}>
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
          aria-pressed={settings.linkedOnly}
          disabled={symbol === null}
          data-fit="2"
          onclick={() => save({ linkedOnly: !settings.linkedOnly })}
        >
          {symbol ?? 'COIN'} ONLY
        </button>
        <span class="count" data-fit="1">{rows.length} SHOWN</span>
      </div>
      {#if note}
        <p class="pempty">{note}</p>
      {:else}
        <table class="ptable" style:--ptable-top="var(--bar-h)">
          <caption class="visually-hidden">
            Whale and large trades on Hyperliquid, newest first. Side is the taker. Arrow keys move
            between rows. Enter sets the row's coin for this panel's link group, B opens the buyer
            and S the seller in a WALLET panel.
          </caption>
          <colgroup>
            <col class="c-time" />
            <col class="c-coin" />
            <col class="c-side" />
            <col class="c-px" />
            <col class="c-size" />
            <col class="c-usd" />
            <col class="c-bar" />
            <col class="c-wallet" />
            <col class="c-wallet" />
          </colgroup>
          <thead>
            <tr>
              <th scope="col">TIME UTC</th>
              <th scope="col">COIN</th>
              <th scope="col">SIDE</th>
              <th scope="col" class="num">PRICE</th>
              <th scope="col" class="num">SIZE</th>
              <th scope="col" class="num">NOTIONAL</th>
              <th scope="col"><span class="visually-hidden">Size on a log scale</span></th>
              <th scope="col">BUYER</th>
              <th scope="col">SELLER</th>
            </tr>
          </thead>
          <tbody bind:this={tbody}>
            {#each rows as row, i (row.key)}
              {@const t = row.event}
              <tr
                data-key={row.key}
                tabindex={i === activeIndex ? 0 : -1}
                data-selected={row.key === activeKey ? '' : undefined}
                class:fresh={row.live && Date.now() - row.arrivedAt < 1_500}
                class:linked={t.coin === symbol}
                onclick={() => setCoin(row)}
                onkeydown={(e) => onRowKey(e, row, i)}
              >
                <td>{utcTime(t.time)}</td>
                <td class="coin strong">{t.coin}</td>
                <td class={t.side === 'buy' ? 'up' : 'down'}>
                  {t.side === 'buy' ? 'BUY' : 'SELL'}
                </td>
                <td class="num">{price(t.px)}</td>
                <td class="num">{size(t.sz)}</td>
                <td class="num strong">{usd(t.notional)}</td>
                <td class="bar-cell" aria-hidden="true">
                  <span
                    class="bar"
                    data-heat={heatStep(t.notional, heat)}
                    style:width="{Math.max(2, heatFraction(t.notional, heat) * 100)}%"
                  ></span>
                </td>
                {#each [t.buyer, t.seller] as address, side (side)}
                  <td>
                    {#if address}
                      <WalletCell
                        {address}
                        identity={whaleFeed.identity(address)}
                        onopen={() => open(row, address)}
                      />
                    {:else}
                      <span class="muted">--</span>
                    {/if}
                  </td>
                {/each}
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
    min-width: calc(107ch + 18 * var(--space-3));
  }
  .c-time {
    width: calc(8ch + 2 * var(--space-3));
  }
  .c-coin {
    width: calc(9ch + 2 * var(--space-3));
  }
  .c-side {
    width: calc(4ch + 2 * var(--space-3));
  }
  .c-px {
    width: calc(10ch + 2 * var(--space-3));
  }
  .c-size {
    width: calc(8ch + 2 * var(--space-3));
  }
  .c-usd {
    width: calc(8ch + 2 * var(--space-3));
  }
  .c-bar {
    width: calc(12ch + 2 * var(--space-3));
  }
  .c-wallet {
    width: calc(24ch + 2 * var(--space-3));
  }
</style>
