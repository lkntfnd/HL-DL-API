<script lang="ts">
  import type { Notice } from './notice.svelte';

  let { notice }: { notice: Notice } = $props();
</script>

<p class="notice" class:shown={notice.text !== ''} role="status">{notice.text}</p>

<style>
  .notice {
    position: absolute;
    top: var(--space-2);
    left: 50%;
    z-index: 4;
    transform: translateX(-50%);
    color: var(--text);
    line-height: var(--row-h);
    white-space: nowrap;
    pointer-events: none;
  }
  .notice.shown {
    padding: 0 var(--space-3);
    background: var(--panel-raised);
    border: 1px solid var(--rule-strong);
  }
</style>
