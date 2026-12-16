<script lang="ts">
  import { price, size, usd, utcTime } from '../../format';
  import { NO_IDENTITY, type Identity } from '../_positions/wallet';
  import WalletCell from '../_positions/WalletCell.svelte';
  import type { Print } from './prints';

  interface Props {
    prints: readonly Print[];
    identities: ReadonlyMap<string, Identity>;
    onopen: (address: string) => void;
  }

  let { prints, identities, onopen }: Props = $props();

  const SIDE = {
    'liq-long': { text: 'LONG LIQ', tone: 'down' },
    'liq-short': { text: 'SHORT LIQ', tone: 'up' },
    'whale-buy': { text: 'BUY', tone: 'up' },
    'whale-sell': { text: 'SELL', tone: 'down' },
  } as const;

  const ROLE = { liquidated: 'LIQD', buyer: 'B', seller: 'S' } as const;
</script>

<table>
  <caption class="visually-hidden">Prints in this bar, largest first</caption>
  <thead>
    <tr>
      <th scope="col">Time</th>
      <th scope="col">Venue</th>
      <th scope="col">Side</th>
      <th scope="col" class="num">Size</th>
      <th scope="col" class="num">Price</th>
      <th scope="col" class="num">USD</th>
      <th scope="col">Wallet</th>
    </tr>
  </thead>
  <tbody>
    {#each prints as p (p.key)}
      {@const side = SIDE[`${p.event.kind}-${p.event.side}` as keyof typeof SIDE]}
      <tr>
        <td>{utcTime(p.event.time)}</td>
        <td>{p.venue}</td>
        <td class={side.tone}>{side.text}</td>
        <td class="num">{size(p.event.sz)}</td>
        <td class="num">{price(p.event.px)}</td>
        <td class="num strong">{usd(p.event.notional)}</td>
        <td>
          <span class="wallets">
            {#each p.wallets as w, i (i)}
              {#if w.kind === 'address'}
                <span class="wallet">
                  <span class="role" title={w.role} aria-hidden="true">{ROLE[w.role]}</span>
                  <span class="visually-hidden">{w.role}</span>
                  <WalletCell
                    address={w.address}
                    identity={identities.get(w.address.toLowerCase()) ?? NO_IDENTITY}
                    onopen={() => onopen(w.address)}
                    tabbable
                  />
                </span>
              {:else}
                <span class="missing">{w.text}</span>
              {/if}
            {/each}
          </span>
        </td>
      </tr>
    {/each}
  </tbody>
</table>

<style>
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
    vertical-align: middle;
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
  .strong {
    color: var(--text);
  }
  .up {
    color: var(--up);
  }
  .down {
    color: var(--down);
  }
  .wallets {
    display: inline-flex;
    gap: var(--space-5);
  }
  .wallet {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }
  .role {
    color: var(--text-3);
  }
  .missing {
    color: var(--text-3);
  }
</style>
