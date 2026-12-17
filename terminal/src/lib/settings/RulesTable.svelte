<script lang="ts">
  import { CHANNELS, saveRules, type NotifyConfig, type RuleKind } from '../api/notify';
  import ActionNote from './ActionNote.svelte';
  import { attempt, IDLE, notifySettings, type ActionState } from './notify.svelte';
  import { checkRows, RULE_LABEL, ruleRows, usesDistance, type RowErrors } from './rules';
  import { tick } from 'svelte';
  import './settings.css';

  let { config }: { config: NotifyConfig } = $props();

  let rows = $state(ruleRows([]));
  let seenRules: unknown = null;
  let tried = $state(false);
  let action = $state<ActionState>(IDLE);

  $effect.pre(() => {
    if (config.rules === seenRules) return;
    seenRules = config.rules;
    rows = ruleRows(config.rules);
    tried = false;
  });

  /** After a failed save the marks follow the cells as they are corrected. */
  const errors = $derived.by(() => {
    if (!tried) return new Map<RuleKind, RowErrors>();
    const checked = checkRows(rows);
    return checked.ok ? new Map<RuleKind, RowErrors>() : checked.errors;
  });
  const FIX = 'Fix the marked cells, then save again.';
  const note = $derived(
    action.phase === 'failed' && action.message === FIX && errors.size === 0 ? IDLE : action,
  );
  const FIELDS = ['minUsd', 'coins', 'distance', 'cooldown'] as const;
  const cellId = (kind: RuleKind, field: keyof RowErrors) => `rule-${kind}-${field}`;

  const CHANNEL_NAME = { telegram: 'Telegram', discord: 'Discord' } as const;
  const errorId = (kind: RuleKind, field: keyof RowErrors) => `rule-${kind}-${field}-error`;
  const locked = $derived(!config.editable);
  const noChannel = $derived(!config.telegram.configured && !config.discord.configured);

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (locked || action.phase === 'busy') return;
    const checked = checkRows(rows);
    if (!checked.ok) {
      tried = true;
      action = { phase: 'failed', message: FIX };
      await tick();
      const first = rows.flatMap((r) =>
        FIELDS.filter((f) => checked.errors.get(r.kind)?.[f]).map((f) => cellId(r.kind, f)),
      )[0];
      if (first) document.getElementById(first)?.focus();
      return;
    }
    tried = false;
    const saved = await attempt(
      'Saving rules',
      (s) => (action = s),
      () => saveRules(checked.rules),
      (c) => {
        const on = c.rules.filter((r) => r.enabled).length;
        return `Saved. ${on} of ${c.rules.length} rules are on.`;
      },
    );
    if (saved) notifySettings.accept(saved);
  }
</script>

<form class="rules" aria-labelledby="rules-title" onsubmit={save} novalidate>
  <h4 id="rules-title" class="title">Alert rules</h4>
  <p class="settings-help">
    Each kind of alert can go to Telegram, Discord or both. An empty minimum means any size; empty
    coins means every coin. The cooldown is the quiet time after an alert of that kind.
    {#if noChannel}
      <strong>
        Connect Telegram or Discord above first; rules without a channel send nothing.
      </strong>
    {/if}
  </p>
  <div class="scroll">
    <table>
      <thead>
        <tr>
          <th scope="col">Alert</th>
          <th scope="col">On</th>
          <th scope="col">Min USD</th>
          <th scope="col">Coins</th>
          <th scope="col">Within %</th>
          <th scope="col">Cooldown s</th>
          {#each CHANNELS as channel (channel)}
            <th scope="col">{CHANNEL_NAME[channel]}</th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each rows as row (row.kind)}
          {@const e = errors.get(row.kind) ?? {}}
          {@const label = RULE_LABEL[row.kind]}
          <tr data-on={row.enabled ? '' : undefined}>
            <th scope="row">{label}</th>
            <td>
              <input
                type="checkbox"
                aria-label="{label} on"
                disabled={locked}
                bind:checked={row.enabled}
              />
            </td>
            <td>
              <input
                class="cell num"
                type="text"
                inputmode="decimal"
                placeholder="any"
                id={cellId(row.kind, 'minUsd')}
                aria-label="{label} min USD"
                aria-invalid={e.minUsd !== undefined}
                aria-describedby={e.minUsd ? errorId(row.kind, 'minUsd') : undefined}
                readonly={locked}
                bind:value={row.minUsd}
              />
            </td>
            <td>
              <input
                class="cell"
                type="text"
                placeholder="all"
                autocapitalize="characters"
                spellcheck="false"
                id={cellId(row.kind, 'coins')}
                aria-label="{label} coins"
                aria-invalid={e.coins !== undefined}
                aria-describedby={e.coins ? errorId(row.kind, 'coins') : undefined}
                readonly={locked}
                bind:value={row.coins}
              />
            </td>
            <td>
              {#if usesDistance(row.kind)}
                <input
                  class="cell num short"
                  type="text"
                  inputmode="decimal"
                  id={cellId(row.kind, 'distance')}
                  aria-label="{label} within % of the liquidation price"
                  aria-invalid={e.distance !== undefined}
                  aria-describedby={e.distance ? errorId(row.kind, 'distance') : undefined}
                  readonly={locked}
                  bind:value={row.distance}
                />
              {:else}
                <span class="na">not used</span>
              {/if}
            </td>
            <td>
              <input
                class="cell num short"
                type="text"
                inputmode="numeric"
                id={cellId(row.kind, 'cooldown')}
                aria-label="{label} cooldown s (seconds)"
                aria-invalid={e.cooldown !== undefined}
                aria-describedby={e.cooldown ? errorId(row.kind, 'cooldown') : undefined}
                readonly={locked}
                bind:value={row.cooldown}
              />
            </td>
            {#each CHANNELS as channel (channel)}
              <td>
                <input
                  type="checkbox"
                  aria-label="{label} to {CHANNEL_NAME[channel]}"
                  disabled={locked}
                  bind:checked={row.channels[channel]}
                />
              </td>
            {/each}
          </tr>
          {#each Object.entries(e) as [field, message] (field)}
            <tr class="error-row">
              <td colspan={6 + CHANNELS.length}>
                <p class="settings-error" id={errorId(row.kind, field as keyof RowErrors)}>
                  {label}: {message}
                </p>
              </td>
            </tr>
          {/each}
        {/each}
      </tbody>
    </table>
  </div>
  <div class="settings-actions">
    <button
      type="submit"
      class="settings-btn primary"
      aria-disabled={locked || action.phase === 'busy'}
    >
      Save rules
    </button>
  </div>
  <ActionNote state={note} />
</form>

<style>
  .rules {
    display: grid;
    gap: var(--space-4);
    min-width: 0;
  }
  .title {
    color: var(--amber);
    font-weight: 700;
  }
  .scroll {
    max-width: 100%;
    overflow-x: auto;
    border: 1px solid var(--rule);
  }
  table {
    min-width: 46rem;
    font-size: var(--fs-2);
  }
  th,
  td {
    height: calc(var(--row-h) + 6px);
    padding: 0 var(--space-3);
    border-bottom: 1px solid var(--rule);
    text-align: left;
    white-space: nowrap;
  }
  thead th {
    background: var(--panel);
    color: var(--text-3);
    font-weight: 400;
  }
  tbody th {
    color: var(--text-2);
    font-weight: 700;
  }
  tr[data-on] th {
    color: var(--text);
  }
  .cell {
    width: 12ch;
    height: 20px;
    padding: 0 var(--space-2);
    background: var(--ground);
    border: 1px solid var(--rule-strong);
    color: var(--text);
  }
  .cell.short {
    width: 7ch;
  }
  .cell.num {
    text-align: right;
  }
  .cell::placeholder {
    color: var(--text-3);
  }
  .cell[aria-invalid='true'] {
    border-color: var(--amber);
    border-style: dashed;
  }
  .cell:disabled,
  .cell:read-only {
    color: var(--text-3);
    border-style: dotted;
  }
  .cell:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -1px;
  }
  @media (pointer: coarse) {
    .cell {
      height: 44px;
    }
    td input[type='checkbox'] {
      width: 24px;
      height: 24px;
    }
    th,
    td {
      height: 52px;
    }
  }
  .na {
    color: var(--text-3);
  }
  .error-row td {
    height: auto;
    padding: var(--space-1) var(--space-3);
  }
</style>
