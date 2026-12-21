<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { CHANNELS, type Channel } from '../../api/notify';
  import { explainPriceAlertError, NOTE_MAX, type PriceAlert } from '../../api/price-alerts';
  import { notifySettings } from '../../settings/notify.svelte';
  import { directionMark, levelText, roundToStep } from '../../state/price-alerts';
  import { priceAlerts } from '../../state/price-alerts.svelte';
  import { parsePriceInput } from '../alerts/price-model';

  interface Props {
    coin: string;
    /** The price under the pointer or cursor; rounded to the coin's price step for the field. */
    price: number;
    mid: number | null;
    oncreated: (alert: PriceAlert) => void;
    oncancel: () => void;
  }

  let { coin, price, mid, oncreated, oncancel }: Props = $props();

  const uid = Math.random().toString(36).slice(2, 9);
  let priceText = $state(untrack(() => levelText(roundToStep(price))));
  let note = $state('');
  let picked = $state<Record<Channel, boolean>>({ telegram: true, discord: true });
  let busy = $state(false);
  let error = $state('');

  onMount(() => {
    if (!notifySettings.config) void notifySettings.refresh();
  });

  const config = $derived(notifySettings.config);
  const configured = $derived<Record<Channel, boolean>>({
    telegram: config?.telegram.configured === true,
    discord: config?.discord.configured === true,
  });
  const anyChannel = $derived(CHANNELS.some((c) => configured[c]));
  const level = $derived(parsePriceInput(priceText));
  const hint = $derived.by(() => {
    if (level === null || mid === null || level === mid) return '';
    const { arrow, word } = directionMark(level > mid ? 'above' : 'below');
    return `${arrow} Fires when ${coin} reaches ${levelText(level)}, ${word} the current ${levelText(mid)}.`;
  });

  const blocked = $derived.by(() => {
    if (priceAlerts.load === 'loading') return 'Loading price alerts.';
    if (priceAlerts.load === 'failed') return priceAlerts.error;
    if (!priceAlerts.enabled) return 'Price alerts are off on this server.';
    if (priceAlerts.reason === 'admin_required') return 'Price alerts need an admin key.';
    if (priceAlerts.reason === 'persistence_required') {
      return 'The server has no HLDL_DATA_DIR, so it cannot store price alerts.';
    }
    return priceAlerts.editable ? '' : 'Price alerts cannot be changed on this server.';
  });

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (busy) return;
    if (level === null) {
      error = 'Enter a price above zero, for example 45000.';
      return;
    }
    busy = true;
    error = '';
    try {
      const text = note.trim();
      const alert = await priceAlerts.create({
        coin,
        price: level,
        ...(text === '' ? {} : { note: text }),
        ...(config === null
          ? {}
          : { channels: CHANNELS.filter((c) => configured[c] && picked[c]) }),
      });
      oncreated(alert);
    } catch (err) {
      error = explainPriceAlertError(err);
    } finally {
      busy = false;
    }
  }
</script>

{#if blocked}
  <div class="form">
    <p class="line" role="status">{blocked}</p>
    {#if priceAlerts.load === 'failed'}
      <div class="actions">
        <button type="button" onclick={() => void priceAlerts.refresh()}>Retry</button>
      </div>
    {/if}
  </div>
{:else}
  <form class="form" onsubmit={submit} novalidate>
    <div class="field">
      <label for="pa-price-{uid}">Price</label>
      <input
        id="pa-price-{uid}"
        class="input"
        type="text"
        inputmode="decimal"
        autocomplete="off"
        data-autofocus
        aria-invalid={error !== '' && level === null ? 'true' : undefined}
        aria-describedby="pa-hint-{uid}"
        bind:value={priceText}
      />
      <p class="hint" id="pa-hint-{uid}">{hint}</p>
    </div>
    <div class="field">
      <label for="pa-note-{uid}">Note (optional)</label>
      <input
        id="pa-note-{uid}"
        class="input"
        type="text"
        maxlength={NOTE_MAX}
        autocomplete="off"
        bind:value={note}
      />
    </div>
    <fieldset class="field channels">
      <legend>Also send to</legend>
      {#each CHANNELS as channel (channel)}
        <label class="check" class:off={!configured[channel]}>
          <input
            type="checkbox"
            disabled={!configured[channel]}
            checked={configured[channel] && picked[channel]}
            onchange={(e) => (picked[channel] = e.currentTarget.checked)}
          />
          {channel === 'telegram' ? 'Telegram' : 'Discord'}
        </label>
      {/each}
      {#if config === null}
        <p class="hint">Sends to every channel set up in Settings.</p>
      {:else if !anyChannel}
        <p class="hint">Only shown in this terminal. Set up Telegram or Discord in Settings.</p>
      {/if}
    </fieldset>
    {#if error}<p class="line error" role="alert">{error}</p>{/if}
    <div class="actions">
      <button type="submit" class="primary" disabled={busy}>Create</button>
      <button type="button" onclick={oncancel}>Cancel</button>
    </div>
  </form>
{/if}

<style>
  .form {
    display: grid;
    gap: var(--space-4);
    min-width: 24ch;
    padding: var(--space-4);
  }
  .field {
    display: grid;
    gap: var(--space-2);
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  label,
  legend {
    padding: 0;
    color: var(--text);
    font-weight: 700;
  }
  .input {
    width: 100%;
    height: 24px;
    padding: 0 var(--space-3);
    background: var(--ground);
    border: 1px solid var(--rule-strong);
    color: var(--text);
  }
  .input:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -1px;
    border-color: var(--focus);
  }
  .input[aria-invalid='true'] {
    border-color: var(--amber);
    border-style: dashed;
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 24px;
    font-weight: 400;
  }
  .check.off {
    color: var(--text-3);
  }
  .check input {
    margin: 0;
  }
  .hint,
  .line {
    max-width: 36ch;
    color: var(--text-2);
    font-size: var(--fs-2);
  }
  .hint:empty {
    display: none;
  }
  .error {
    color: var(--text);
    text-decoration: underline;
    text-decoration-color: var(--amber);
    text-underline-offset: 3px;
  }
  .actions {
    display: flex;
    gap: var(--space-3);
  }
  button {
    min-height: 24px;
    padding: 0 var(--space-5);
    background: transparent;
    border: 1px solid var(--rule-strong);
    color: var(--text);
    font-weight: 700;
  }
  button:hover:not(:disabled) {
    border-color: var(--amber);
    color: var(--amber);
  }
  button.primary {
    background: var(--amber);
    border-color: var(--amber);
    color: var(--on-amber);
  }
  button.primary:hover:not(:disabled) {
    background: var(--amber-hover);
    border-color: var(--amber-hover);
    color: var(--on-amber);
  }
  button:disabled {
    color: var(--text-3);
    border-style: dotted;
  }
  @media (pointer: coarse) {
    button,
    .input,
    .check {
      min-height: 44px;
    }
    .check input {
      width: 24px;
      height: 24px;
    }
  }
</style>
