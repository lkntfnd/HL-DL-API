<script lang="ts">
  let { fraction, signed = true }: { fraction: number; signed?: boolean } = $props();
  const width = $derived(`${Math.min(1, Math.abs(fraction)) * (signed ? 50 : 100)}%`);
</script>

<span class="track" aria-hidden="true">
  {#if signed}
    <span class="axis"></span>
  {/if}
  {#if fraction !== 0}
    <span class="bar" class:neg={signed && fraction < 0} class:plain={!signed} style:width></span>
  {/if}
</span>

<style>
  .track {
    position: relative;
    display: block;
    height: 8px;
  }
  .axis {
    position: absolute;
    left: 50%;
    top: -2px;
    bottom: -2px;
    width: 1px;
    background: var(--rule-strong);
  }
  .bar {
    position: absolute;
    top: 0;
    bottom: 0;
    left: calc(50% + 1px);
    background: var(--up);
  }
  .bar.plain {
    left: 0;
    background: var(--amber-dim);
  }
  .bar.neg {
    left: auto;
    right: calc(50% + 1px);
    background: var(--down);
  }
</style>
