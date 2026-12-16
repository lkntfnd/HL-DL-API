<script lang="ts">
  let { long, short }: { long: number; short: number } = $props();
  const total = $derived(long + short);
  const longPct = $derived(total > 0 ? Math.round((long / total) * 100) : null);
</script>

<span class="imbalance">
  <span class="label">
    {#if longPct === null}
      <span class="muted">--</span>
    {:else if longPct >= 50}
      L {longPct}%
    {:else}
      S {100 - longPct}%
    {/if}
  </span>
  <span class="track" aria-hidden="true">
    {#if longPct !== null}
      {#if longPct > 0}<span class="long" style:flex-grow={longPct}></span>{/if}
      {#if longPct < 100}<span class="short" style:flex-grow={100 - longPct}></span>{/if}
    {/if}
  </span>
</span>

<style>
  .imbalance {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .label {
    flex: 0 0 6ch;
  }
  .track {
    display: flex;
    gap: 2px;
    flex: 1 1 auto;
    height: 8px;
    border-left: 1px solid var(--rule-strong);
    border-right: 1px solid var(--rule-strong);
  }
  .long {
    flex-basis: 0;
    background: var(--down);
  }
  .short {
    flex-basis: 0;
    background: var(--up);
  }
</style>
