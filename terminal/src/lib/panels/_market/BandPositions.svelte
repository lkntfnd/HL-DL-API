<script lang="ts">
  import { onMount } from 'svelte';
  import { ApiError, get, isAbort } from '../../api/client';
  import { price, usd } from '../../format';
  import { errorMessage } from '../frame';
  import WalletCell from '../_positions/WalletCell.svelte';
  import { positionsInBand, type LabeledPosition } from './band-positions';
  import type { Band } from './bands';

  interface Props {
    coin: string;
    band: Band;
    onopen: (address: string) => void;
  }

  let { coin, band, onopen }: Props = $props();

  // The positions endpoint caps each side at 500; the liquidation map counts every tracked position.
  const LIMIT = 500;

  let rows = $state.raw<LabeledPosition[] | null>(null);
  let failure = $state<string | null>(null);

  onMount(() => {
    const controller = new AbortController();
    get('/api/positions.json', { query: { coin, limit: LIMIT } }, { signal: controller.signal })
      .then((data) => (rows = positionsInBand([...data.longs, ...data.shorts], coin, band)))
      .catch((e: unknown) => {
        if (isAbort(e)) return;
        failure = e instanceof ApiError ? errorMessage(e) : 'The positions could not be read.';
      });
    return () => controller.abort();
  });
</script>

<p class="summary">
  {price(band.low)} to {price(band.high)}. Longs {usd(band.longUsd)}, shorts {usd(band.shortUsd)}, {band.positions}
  tracked {band.positions === 1 ? 'position' : 'positions'}.
</p>
{#if failure}
  <p class="note" role="alert">{failure}</p>
{:else if rows === null}
  <p class="note" role="status">Loading {coin} positions.</p>
{:else if rows.length === 0}
  <p class="note" role="status">
    None of the {LIMIT} largest tracked {coin} longs and shorts liquidates in this band. Smaller positions
    count in the map but are not listed by the server.
  </p>
{:else}
  <table>
    <caption class="visually-hidden">
      Tracked {coin} positions liquidating between {price(band.low)} and {price(band.high)}, largest
      first
    </caption>
    <thead>
      <tr>
        <th scope="col">Wallet</th>
        <th scope="col">Side</th>
        <th scope="col" class="num">Notional</th>
        <th scope="col" class="num">Liq price</th>
        <th scope="col" class="num">Lev</th>
      </tr>
    </thead>
    <tbody>
      {#each rows as p (`${p.address}|${p.side}`)}
        <tr>
          <td>
            <WalletCell
              address={p.address}
              identity={{ label: p.label, tags: p.tags }}
              onopen={() => onopen(p.address)}
              tabbable
            />
          </td>
          <td class={p.side === 'long' ? 'down' : 'up'}>{p.side === 'long' ? 'LONG' : 'SHORT'}</td>
          <td class="num">{usd(p.notional)}</td>
          <td class="num">{price(p.liquidation_px)}</td>
          <td class="num">{p.leverage === undefined ? '--' : `${p.leverage.toFixed(1)}x`}</td>
        </tr>
      {/each}
    </tbody>
  </table>
  {#if rows.length < band.positions}
    <p class="note">
      {rows.length} of {band.positions} shown. The list covers the {LIMIT} largest tracked longs and shorts.
    </p>
  {/if}
{/if}

<style>
  .summary,
  .note {
    padding: var(--space-3) var(--space-4);
    max-width: 56ch;
  }
  .summary {
    color: var(--text);
    border-bottom: 1px solid var(--rule);
  }
  .note {
    color: var(--text-2);
  }
  table {
    border-collapse: collapse;
  }
  th,
  td {
    height: var(--row-h);
    padding: 0 var(--space-3);
    white-space: nowrap;
    text-align: left;
    font-weight: 400;
  }
  th {
    color: var(--text-3);
  }
  td {
    color: var(--text-2);
  }
  .num {
    text-align: right;
  }
  .up {
    color: var(--up);
  }
  .down {
    color: var(--down);
  }
</style>
