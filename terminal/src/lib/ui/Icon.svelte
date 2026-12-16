<script lang="ts">
  type Name =
    'settings' | 'split-right' | 'split-below' | 'close' | 'plus' | 'sort-asc' | 'sort-desc';
  let { name }: { name: Name } = $props();
</script>

<svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true" focusable="false">
  {#if name === 'settings'}
    <path d="M1 3h10M1 9h10M4 1.5v3M8 7.5v3" />
  {:else if name === 'split-right'}
    <path d="M1.5 1.5h9v9h-9zM6 1.5v9" />
  {:else if name === 'split-below'}
    <path d="M1.5 1.5h9v9h-9zM1.5 6h9" />
  {:else if name === 'plus'}
    <path d="M6 1.5v9M1.5 6h9" />
  {:else if name === 'sort-asc'}
    <path class="solid" d="M2.5 8.5h7L6 3z" />
  {:else if name === 'sort-desc'}
    <path class="solid" d="M2.5 3.5h7L6 9z" />
  {:else}
    <path d="M2 2l8 8M10 2l-8 8" />
  {/if}
</svg>

<style>
  svg {
    display: block;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: square;
  }
  .solid {
    fill: currentColor;
    stroke: none;
  }
</style>
