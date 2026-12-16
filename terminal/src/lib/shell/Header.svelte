<script lang="ts">
  import { clock } from '../data/clock.svelte';
  import { useResource } from '../data/resource.svelte';
  import { utcTime } from '../format';
  import CommandLine from './CommandLine.svelte';
  import { feedStatuses } from './health';
  import WorkspaceTabs from './WorkspaceTabs.svelte';

  const health = useResource(() => ({ endpoint: '/health' }), { everyMs: 10_000 });
  const feeds = $derived(feedStatuses(health.data?.feeds ?? [], clock.now));
  const down = $derived(feeds.filter((f) => f.state !== 'ok'));
  const healthSummary = $derived.by(() => {
    if (health.error && !health.data) return 'Feed health unknown: /health did not answer.';
    if (feeds.length === 0) return 'Feed health loading.';
    if (down.length === 0) return `All ${feeds.length} feeds healthy.`;
    return `${down.length} of ${feeds.length} feeds unhealthy: ${down
      .map((f) => `${f.label} ${f.state === 'down' ? 'disconnected' : 'silent'}`)
      .join(', ')}.`;
  });
</script>

<header class="header">
  <div class="command-slot">
    <CommandLine />
  </div>
  <WorkspaceTabs />
  <time class="clock" datetime={new Date(clock.now).toISOString()}>
    {utcTime(clock.now)} UTC
  </time>
  <div class="health" title={healthSummary}>
    <span class="visually-hidden">{healthSummary}</span>
    <span class="dots" aria-hidden="true">
      {#each feeds as feed (feed.name)}
        {#if feed.state === 'down'}
          <svg class="dot" data-state="down" viewBox="0 0 8 8"><path d="M1 1 7 7M7 1 1 7" /></svg>
        {:else}
          <span class="dot" data-state={feed.state}></span>
        {/if}
      {/each}
    </span>
    <span class="count" aria-hidden="true">
      {#if health.error && !health.data}
        FEEDS ?
      {:else if down.length > 0}
        {down.length} DOWN
      {:else}
        FEEDS OK
      {/if}
    </span>
  </div>
</header>

<style>
  .header {
    display: grid;
    grid-template-columns: minmax(20rem, 1fr) minmax(0, max-content) auto auto;
    align-items: stretch;
    gap: var(--space-5);
    height: calc(var(--bar-h) + 6px);
    padding: var(--space-1) var(--space-4);
    background: var(--ground);
    border-bottom: 1px solid var(--rule);
  }
  .command-slot {
    min-width: 0;
  }
  .header > :global(.tabbar) {
    max-width: 55vw;
  }
  .clock {
    display: flex;
    align-items: center;
    color: var(--amber);
    font-weight: 700;
    white-space: nowrap;
  }
  .health {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    color: var(--text-2);
    font-size: var(--fs-2);
  }
  .dots {
    display: flex;
    gap: 3px;
  }
  .dot {
    width: 8px;
    height: 8px;
    background: var(--text-2);
  }
  .dot[data-state='silent'] {
    background: transparent;
    border: 1px solid var(--amber);
  }
  .dot[data-state='down'] {
    background: none;
    stroke: var(--down);
    stroke-width: 1.5;
  }

  @media (max-width: 899px) {
    .header {
      grid-template-columns: minmax(0, 1fr) auto auto;
      grid-auto-rows: calc(var(--bar-h) + 2px);
      row-gap: var(--space-2);
      height: auto;
    }
    .command-slot,
    .header > :global(.tabbar) {
      grid-column: 1 / -1;
      max-width: none;
    }
    .clock {
      grid-column: 1;
    }
  }
</style>
