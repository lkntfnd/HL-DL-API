<script lang="ts" generics="V extends string | number">
  interface Props {
    label: string;
    value: V;
    options: readonly { value: V; label: string; title?: string | undefined; disabled?: boolean }[];
    onchange: (value: V) => void;
    /** Fit step at which the buttons give way to a compact select (see lib/ui/fit.ts). */
    fit?: number;
  }

  let { label, value, options, onchange, fit }: Props = $props();
  const listed = $derived(options.some((o) => o.value === value));

  function pick(raw: string) {
    const option = options.find((o) => String(o.value) === raw);
    if (option && !option.disabled) onchange(option.value);
  }
</script>

<span class="seg" role="group" aria-label={label} data-fit={fit}>
  {#each options as option (option.value)}
    <button
      type="button"
      aria-pressed={option.value === value}
      title={option.title}
      disabled={option.disabled}
      onclick={() => onchange(option.value)}
    >
      {option.label}
    </button>
  {/each}
</span>
{#if fit !== undefined}
  <select
    aria-label={label}
    data-fit-alt={fit}
    value={String(value)}
    onchange={(e) => pick(e.currentTarget.value)}
  >
    {#if !listed}
      <option value={String(value)} disabled>{label}</option>
    {/if}
    {#each options as option (option.value)}
      <option value={String(option.value)} disabled={option.disabled}>{option.label}</option>
    {/each}
  </select>
{/if}

<style>
  .seg {
    display: inline-flex;
    gap: var(--space-1);
  }
  button {
    position: relative;
    min-width: 24px;
    height: calc(var(--bar-h) - 6px);
    padding: 0 var(--space-2);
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
  button[aria-pressed='true'] {
    border-color: currentColor;
    font-weight: 700;
  }
  button:hover:not(:disabled) {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  button:disabled {
    opacity: 0.5;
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
