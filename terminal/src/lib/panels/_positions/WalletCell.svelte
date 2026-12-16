<script lang="ts">
  import { copyText } from './clipboard';
  import { badges, shortAddress, type Identity } from './wallet';

  interface Props {
    address: string;
    identity: Identity;
    onopen?: () => void;
    tabbable?: boolean;
  }

  let { address, identity, onopen, tabbable = false }: Props = $props();

  let copied = $state<'ok' | 'failed' | null>(null);
  let timer: ReturnType<typeof setTimeout> | null = null;

  async function copy(e: MouseEvent) {
    e.stopPropagation();
    copied = (await copyText(address)) ? 'ok' : 'failed';
    if (timer !== null) clearTimeout(timer);
    timer = setTimeout(() => (copied = null), 1_200);
  }

  function open(e: MouseEvent) {
    if (!onopen) return;
    e.stopPropagation();
    onopen();
  }

  const marks = $derived(badges(identity.tags));
</script>

<span class="wallet">
  {#if onopen}
    <button
      type="button"
      class="addr"
      tabindex={tabbable ? 0 : -1}
      title="Open {address} in WALLET"
      onclick={open}
    >
      <span aria-hidden="true">{shortAddress(address)}</span>
      <span class="visually-hidden">Open wallet {address}</span>
    </button>
  {:else}
    <span class="addr" title={address}>
      <span aria-hidden="true">{shortAddress(address)}</span>
      <span class="visually-hidden">{address}</span>
    </span>
  {/if}
  {#if identity.label}
    <span class="badge label" title={identity.label}>{identity.label}</span>
  {/if}
  {#each marks as mark (mark.text)}
    <span class="badge" title={mark.title}>{mark.text}</span>
  {/each}
  <button
    type="button"
    class="copy"
    tabindex={tabbable ? 0 : -1}
    aria-label="Copy address {address}"
    title={copied === 'ok' ? 'Copied' : copied === 'failed' ? 'Copy failed' : 'Copy address'}
    data-state={copied}
    onclick={copy}
  >
    {#if copied !== null}
      <span class="done" aria-hidden="true">{copied === 'ok' ? 'OK' : 'FAIL'}</span>
    {:else}
      <svg viewBox="0 0 12 12" width="11" height="11" aria-hidden="true" focusable="false">
        <path d="M4.5 4.5h6v6h-6zM7.5 2.5v-1h-6v6h1" />
      </svg>
    {/if}
  </button>
  <span class="visually-hidden" role="status">
    {copied === 'ok' ? 'Address copied' : copied === 'failed' ? 'Copy failed' : ''}
  </span>
</span>

<style>
  .wallet {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    max-width: 100%;
    min-width: 0;
    vertical-align: middle;
  }
  .addr {
    position: relative;
    flex: none;
    padding: 0;
    background: transparent;
    border: 0;
    color: var(--text);
    text-align: left;
  }
  button.addr::after {
    content: '';
    position: absolute;
    inset: -4px;
  }
  button.addr:hover {
    color: var(--amber);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .badge {
    flex: none;
    padding: 0 var(--space-2);
    border: 1px solid var(--rule-strong);
    color: var(--text-2);
    font-size: var(--fs-1);
    line-height: calc(var(--row-h) - 6px);
  }
  .badge.label {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 14ch;
    overflow: hidden;
    text-overflow: ellipsis;
    border-color: var(--amber-dim);
    color: var(--amber);
  }
  .copy {
    position: relative;
    flex: none;
    display: grid;
    place-items: center;
    min-width: 16px;
    height: 16px;
    padding: 0;
    background: transparent;
    border: 0;
    color: var(--text-3);
  }
  .copy::after {
    content: '';
    position: absolute;
    inset: -4px;
  }
  .copy:hover {
    color: var(--amber);
  }
  .copy[data-state='failed'] .done {
    color: var(--down);
  }
  .done {
    font-size: var(--fs-1);
    color: var(--amber);
  }
  svg {
    display: block;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: square;
  }
</style>
