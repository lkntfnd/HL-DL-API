<script lang="ts">
  interface Props {
    label: string;
    idPrefix: string;
    tabs: readonly { id: string; label: string }[];
    value: string;
    onselect: (id: string) => void;
    /** Fit step at which the tabs give way to a compact select (see lib/ui/fit.ts). */
    fit?: number;
  }

  let { label, idPrefix, tabs, value, onselect, fit }: Props = $props();

  function onKey(e: KeyboardEvent, index: number) {
    const last = tabs.length - 1;
    const moves: Record<string, number> = {
      ArrowRight: index === last ? 0 : index + 1,
      ArrowLeft: index === 0 ? last : index - 1,
      Home: 0,
      End: last,
    };
    const target = moves[e.key];
    const tab = target === undefined ? undefined : tabs[target];
    if (!tab) return;
    e.preventDefault();
    onselect(tab.id);
    document.getElementById(`${idPrefix}-tab-${tab.id}`)?.focus();
  }
</script>

<div class="tabs" role="tablist" aria-label={label} data-fit={fit}>
  {#each tabs as tab, i (tab.id)}
    <button
      type="button"
      role="tab"
      id="{idPrefix}-tab-{tab.id}"
      aria-selected={tab.id === value}
      aria-controls="{idPrefix}-panel"
      tabindex={tab.id === value ? 0 : -1}
      onclick={() => onselect(tab.id)}
      onkeydown={(e) => onKey(e, i)}
    >
      {tab.label}
    </button>
  {/each}
</div>
{#if fit !== undefined}
  <select
    aria-label={label}
    data-fit-alt={fit}
    {value}
    onchange={(e) => onselect(e.currentTarget.value)}
  >
    {#each tabs as tab (tab.id)}
      <option value={tab.id}>{tab.label}</option>
    {/each}
  </select>
{/if}

<style>
  .tabs {
    display: flex;
    gap: var(--space-1);
  }
  button {
    position: relative;
    min-width: 24px;
    height: calc(var(--bar-h) - 6px);
    padding: 0 var(--space-3);
    background: transparent;
    border: 1px solid transparent;
    color: inherit;
    font-size: var(--fs-2);
  }
  button::after {
    content: '';
    position: absolute;
    inset: -4px 0;
  }
  button[aria-selected='true'] {
    border-color: currentColor;
    font-weight: 700;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  button:hover {
    border-color: currentColor;
  }
  select {
    height: calc(var(--bar-h) - 6px);
    padding: 0 var(--space-1);
    background: transparent;
    border: 1px solid currentColor;
    color: inherit;
    font-size: var(--fs-2);
    font-weight: 700;
  }
  select:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  option {
    background: var(--panel);
    color: var(--text);
    font-weight: 400;
  }
</style>
