<script lang="ts">
  import { tick } from 'svelte';
  import { stream } from '../../api/stream.svelte';
  import { explainPriceAlertError, type PriceAlert } from '../../api/price-alerts';
  import { MISSING, signedPercent, utcDateTime } from '../../format';
  import { directionMark, levelText, lineTitle } from '../../state/price-alerts';
  import { priceAlerts } from '../../state/price-alerts.svelte';
  import { ui } from '../../shell/ui.svelte';
  import { ariaSort, nextSort, type SortState } from '../_derivs/sort';
  import { rowKeydown } from '../_misc/nav';
  import '../_misc/table.css';
  import SortHeader from '../_positions/SortHeader.svelte';
  import {
    distanceOf,
    parsePriceInput,
    sortAlerts,
    TEXT_KEYS,
    timeOf,
    type PriceSortKey,
  } from './price-model';

  let { panelId }: { panelId: string } = $props();

  let sort = $state<SortState<PriceSortKey>>({ key: 'time', dir: 'desc' });
  let mids = $state.raw<Record<string, number>>({});
  let editingId = $state<string | null>(null);
  let editText = $state('');
  let confirming = $state<string | null>(null);
  let busy = $state(false);
  let note = $state<{ text: string; failed: boolean }>({ text: '', failed: false });

  const watched = $derived(new Set(priceAlerts.alerts.map((a) => a.coin)));
  const rows = $derived(sortAlerts(priceAlerts.alerts, sort.key, sort.dir, mids));

  $effect(() => {
    const coins = watched;
    return stream.on('mids', (event) => {
      let next: Record<string, number> | null = null;
      for (const coin of coins) {
        const m = event.mids[coin];
        if (m !== undefined && m !== mids[coin]) (next ??= { ...mids })[coin] = m;
      }
      if (next) mids = next;
    });
  });

  const header = (key: PriceSortKey, label: string, numeric = false, title?: string) => ({
    key,
    label,
    numeric,
    title,
  });
  const HEADERS = [
    header('coin', 'COIN'),
    header('direction', 'DIRECTION'),
    header('price', 'PRICE', true),
    header('distance', 'FROM MID', true, 'Distance of the level from the current mid price'),
  ];
  const HEADERS_END = [
    header('state', 'STATE'),
    header('time', 'TIME UTC', false, 'Created time, or the time it fired'),
  ];

  const sortOf = (key: PriceSortKey) => ariaSort(sort, key);
  const onsort = (key: PriceSortKey) => (sort = nextSort(sort, key, TEXT_KEYS));

  const idOf = (kind: string, alert: PriceAlert) => `${panelId}-pa-${kind}-${alert.id}`;

  async function act(work: () => Promise<string>, after?: () => Promise<void>) {
    if (busy) return;
    busy = true;
    try {
      note = { text: await work(), failed: false };
    } catch (e) {
      note = { text: explainPriceAlertError(e), failed: true };
    } finally {
      busy = false;
    }
    await after?.();
  }

  const label = (a: PriceAlert) => `${a.coin} ${lineTitle(a)}`;

  function rearm(a: PriceAlert) {
    void act(async () => {
      const next = await priceAlerts.update(a.id, { rearm: true });
      return `Re-armed ${label(next)}.`;
    });
  }

  function startEdit(a: PriceAlert) {
    confirming = null;
    editingId = a.id;
    editText = levelText(a.price);
  }

  async function cancelEdit(a: PriceAlert, restore: boolean) {
    editingId = null;
    if (!restore) return;
    await tick();
    document.getElementById(idOf('edit', a))?.focus();
  }

  function saveEdit(a: PriceAlert) {
    const value = parsePriceInput(editText);
    if (value === null) {
      note = { text: 'Enter a price above zero, for example 45000.', failed: true };
      return;
    }
    if (value === a.price) return void cancelEdit(a, true);
    void act(
      async () => {
        const next = await priceAlerts.update(a.id, { price: value });
        editingId = null;
        return `Moved to ${label(next)}.`;
      },
      async () => {
        await tick();
        document.getElementById(idOf('edit', a))?.focus();
      },
    );
  }

  function remove(a: PriceAlert) {
    if (confirming !== a.id) {
      confirming = a.id;
      return;
    }
    confirming = null;
    void act(
      async () => {
        await priceAlerts.remove(a.id);
        return `Deleted ${label(a)}.`;
      },
      async () => {
        await tick();
        ui.focusPanel(panelId);
      },
    );
  }

  function onInputKey(e: KeyboardEvent, a: PriceAlert) {
    if (e.key === 'Enter') {
      e.preventDefault();
      saveEdit(a);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      void cancelEdit(a, true);
    }
  }

  function leaveRow(e: FocusEvent, a: PriceAlert) {
    const next = e.relatedTarget as Node | null;
    if (next && e.currentTarget instanceof Node && e.currentTarget.contains(next)) return;
    if (editingId === a.id) editingId = null;
    if (confirming === a.id) confirming = null;
  }

  function select(el: HTMLInputElement) {
    el.focus();
    el.select();
  }
</script>

{#if !priceAlerts.editable}
  <p class="state-note" role="note">
    {#if priceAlerts.reason === 'admin_required'}
      Your key can read price alerts but not change them. Changes need an admin key.
    {:else if priceAlerts.reason === 'persistence_required'}
      The server has no HLDL_DATA_DIR, so price alerts cannot be changed.
    {:else}
      Price alerts cannot be changed on this server.
    {/if}
  </p>
{/if}
<p class="state-note" class:failed={note.failed} role="status">{note.text}</p>
<table class="misc-table price">
  <caption class="visually-hidden">
    Price alerts. Armed ones fire once when the mid price reaches the level.
  </caption>
  <colgroup>
    <col class="c-coin" />
    <col class="c-dir" />
    <col class="c-px" />
    <col class="c-dist" />
    <col />
    <col class="c-state" />
    <col class="c-time" />
    <col class="c-act" />
  </colgroup>
  <thead>
    <tr>
      {#each HEADERS as h (h.key)}
        <SortHeader
          label={h.label}
          title={h.title}
          numeric={h.numeric}
          sort={sortOf(h.key)}
          onsort={() => onsort(h.key)}
        />
      {/each}
      <th scope="col">NOTE</th>
      {#each HEADERS_END as h (h.key)}
        <SortHeader
          label={h.label}
          title={h.title}
          sort={sortOf(h.key)}
          onsort={() => onsort(h.key)}
        />
      {/each}
      <th scope="col"><span class="visually-hidden">Actions</span></th>
    </tr>
  </thead>
  <tbody>
    {#each rows as a, i (a.id)}
      {@const mark = directionMark(a.direction)}
      {@const dist = distanceOf(a, mids)}
      <tr
        tabindex={i === 0 ? 0 : -1}
        class:fired={a.state === 'triggered'}
        onkeydown={rowKeydown}
        onfocusout={(e) => leaveRow(e, a)}
      >
        <td class="strong">{a.coin}</td>
        <td class={a.direction === 'above' ? 'up' : 'down'}>{mark.arrow} {mark.word}</td>
        <td class="num strong">
          {#if editingId === a.id}
            <input
              id={idOf('input', a)}
              class="edit"
              type="text"
              inputmode="decimal"
              autocomplete="off"
              aria-label="New price for {label(a)}"
              bind:value={editText}
              onkeydown={(e) => onInputKey(e, a)}
              {@attach select}
            />
          {:else}
            {levelText(a.price)}
          {/if}
        </td>
        <td class="num">{dist === null ? MISSING : signedPercent(dist)}</td>
        <td title={a.note ?? undefined}>{a.note ?? MISSING}</td>
        <td class:armed={a.state === 'armed'}>
          {a.state === 'armed'
            ? 'ARMED'
            : `FIRED${a.triggered_px === null ? '' : ` at ${levelText(a.triggered_px)}`}`}
        </td>
        <td>{utcDateTime(timeOf(a))}</td>
        <td class="actions">
          <div>
            {#if priceAlerts.editable}
              {#if editingId === a.id}
                <button type="button" onclick={() => saveEdit(a)} disabled={busy}>Save</button>
                <button type="button" onclick={() => cancelEdit(a, true)}>Cancel</button>
              {:else}
                {#if a.state === 'triggered'}
                  <button type="button" onclick={() => rearm(a)} disabled={busy}>Re-arm</button>
                {/if}
                <button type="button" id={idOf('edit', a)} onclick={() => startEdit(a)}>
                  Edit price
                </button>
                <button
                  type="button"
                  class:confirm={confirming === a.id}
                  disabled={busy}
                  onclick={() => remove(a)}
                  onblur={() => {
                    if (confirming === a.id) confirming = null;
                  }}
                >
                  {confirming === a.id ? 'Confirm delete' : 'Delete'}
                </button>
              {/if}
            {/if}
          </div>
        </td>
      </tr>
    {/each}
  </tbody>
</table>

<style>
  .price {
    min-width: calc(101ch + 16 * var(--space-3));
  }
  .c-coin {
    width: calc(14ch + 2 * var(--space-3));
  }
  .c-dir {
    width: calc(12ch + 2 * var(--space-3));
  }
  .c-px {
    width: calc(14ch + 2 * var(--space-3));
  }
  .c-dist {
    width: calc(10ch + 2 * var(--space-3));
  }
  .c-state {
    width: calc(11ch + 2 * var(--space-3));
  }
  .c-time {
    width: calc(19ch + 2 * var(--space-3));
  }
  .c-act {
    width: calc(36ch + 2 * var(--space-3));
  }
  .misc-table tbody td {
    height: max(var(--row-h), 24px);
  }
  .state-note {
    min-height: var(--row-h);
    padding: 0 var(--space-4);
    color: var(--text-2);
    font-size: var(--fs-2);
    line-height: var(--row-h);
  }
  .state-note:empty {
    display: none;
  }
  .state-note.failed {
    color: var(--text);
    text-decoration: underline;
    text-decoration-color: var(--amber);
    text-underline-offset: 3px;
  }
  .fired td:not(.actions) {
    color: var(--text-3);
  }
  .armed {
    color: var(--amber);
  }
  .actions > div {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
  }
  .actions {
    overflow: visible;
  }
  .actions button {
    min-height: 24px;
    padding: 0 var(--space-3);
    background: transparent;
    border: 1px solid var(--rule-strong);
    color: var(--text-2);
  }
  .actions button:hover:not(:disabled) {
    border-color: var(--amber);
    color: var(--amber);
  }
  .actions button:disabled {
    color: var(--text-3);
    border-style: dotted;
  }
  .actions button.confirm {
    background: var(--amber);
    border-color: var(--amber);
    color: var(--on-amber);
    font-weight: 700;
  }
  .edit {
    width: 100%;
    height: 24px;
    padding: 0 var(--space-3);
    background: var(--ground);
    border: 1px solid var(--rule-strong);
    color: var(--text);
    text-align: right;
  }
  .edit:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -1px;
    border-color: var(--focus);
  }
  @media (pointer: coarse) {
    .actions button,
    .edit {
      min-height: 44px;
    }
    .misc-table tbody td {
      height: 44px;
    }
  }
</style>
