<script lang="ts" generics="V extends string">
  interface Props {
    label: string;
    value: V;
    options: readonly { value: V; label: string }[];
    onchange: (value: V) => void;
    /** Fit step at which the buttons give way to a compact select (see lib/ui/fit.ts). */
    fit?: number;
  }

  let { label, value, options, onchange, fit }: Props = $props();
  let group = $state<HTMLElement>();
  const tabStop = $derived(
    Math.max(
      0,
      options.findIndex((o) => o.value === value),
    ),
  );

  function onkeydown(e: KeyboardEvent, index: number) {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (step === undefined) return;
    e.preventDefault();
    const next = options[(index + step + options.length) % options.length];
    if (!next) return;
    onchange(next.value);
    group?.querySelector<HTMLElement>(`[data-value="${CSS.escape(next.value)}"]`)?.focus();
  }
</script>

<span class="seg" role="radiogroup" aria-label={label} bind:this={group} data-fit={fit}>
  {#each options as option, i (option.value)}
    <button
      type="button"
      role="radio"
      data-value={option.value}
      aria-checked={option.value === value}
      tabindex={i === tabStop ? 0 : -1}
      onclick={() => onchange(option.value)}
      onkeydown={(e) => onkeydown(e, i)}
    >
      {option.label}
    </button>
  {/each}
</span>
{#if fit !== undefined}
  <select
    aria-label={label}
    data-fit-alt={fit}
    {value}
    onchange={(e) => onchange(e.currentTarget.value as V)}
  >
    {#each options as option (option.value)}
      <option value={option.value}>{option.label}</option>
    {/each}
  </select>
{/if}

<style>
  .seg {
    display: inline-flex;
    height: calc(var(--bar-h) - 6px);
  }
  button {
    position: relative;
    min-width: max(3ch, 24px);
    padding: 0 var(--space-2);
    border: 1px solid transparent;
    background: transparent;
    color: inherit;
    font-size: var(--fs-2);
  }
  button::after {
    content: '';
    position: absolute;
    inset: -4px 0;
  }
  button[aria-checked='true'] {
    border-color: currentColor;
    font-weight: 700;
  }
  button:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  button:focus-visible,
  select:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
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
  option {
    background: var(--panel);
    color: var(--text);
    font-weight: 400;
  }
</style>
