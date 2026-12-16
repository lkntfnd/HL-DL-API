<script lang="ts" generics="V extends string | number">
  interface Props {
    label: string;
    value: V;
    options: readonly { value: V; label: string; title?: string | undefined; disabled?: boolean }[];
    onchange: (value: V) => void;
  }

  let { label, value, options, onchange }: Props = $props();
</script>

<span class="seg" role="group" aria-label={label}>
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
</style>
