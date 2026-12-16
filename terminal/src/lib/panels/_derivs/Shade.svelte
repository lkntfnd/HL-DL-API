<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    scale: 'diverging' | 'sequential';
    step: number;
    title?: string;
    children: Snippet;
  }

  let { scale, step, title, children }: Props = $props();
</script>

<span class="shade" data-scale={scale} data-step={step} {title}>{@render children()}</span>

<style>
  /* Steps mix the panel with a token in OKLab; arms are matched in lightness and keep --text at 4.6:1 or more. */
  .shade {
    display: block;
    height: calc(var(--row-h) - 2px);
    margin: 1px calc(1px - var(--space-3));
    padding: 0 calc(var(--space-3) - 1px);
    line-height: calc(var(--row-h) - 2px);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  [data-scale='diverging'][data-step='1'] {
    background: color-mix(in oklab, var(--panel), var(--up) 14%);
  }
  [data-scale='diverging'][data-step='2'] {
    background: color-mix(in oklab, var(--panel), var(--up) 26%);
  }
  [data-scale='diverging'][data-step='3'] {
    background: color-mix(in oklab, var(--panel), var(--up) 38%);
  }
  [data-scale='diverging'][data-step='4'] {
    background: color-mix(in oklab, var(--panel), var(--up) 50%);
  }
  [data-scale='diverging'][data-step='-1'] {
    background: color-mix(in oklab, var(--panel), var(--down) 16%);
  }
  [data-scale='diverging'][data-step='-2'] {
    background: color-mix(in oklab, var(--panel), var(--down) 31%);
  }
  [data-scale='diverging'][data-step='-3'] {
    background: color-mix(in oklab, var(--panel), var(--down) 45%);
  }
  [data-scale='diverging'][data-step='-4'] {
    background: color-mix(in oklab, var(--panel), var(--down) 59%);
  }
  [data-scale='sequential'][data-step='1'] {
    background: color-mix(in oklab, var(--panel), var(--amber) 10%);
  }
  [data-scale='sequential'][data-step='2'] {
    background: color-mix(in oklab, var(--panel), var(--amber) 22%);
  }
  [data-scale='sequential'][data-step='3'] {
    background: color-mix(in oklab, var(--panel), var(--amber) 34%);
  }
  [data-scale='sequential'][data-step='4'] {
    background: color-mix(in oklab, var(--panel), var(--amber) 46%);
  }
</style>
