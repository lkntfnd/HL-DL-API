<script lang="ts">
  import { clock } from '../data/clock.svelte';
  import { useResource } from '../data/resource.svelte';
  import { utcTime } from '../format';
  import { shortName } from '../state/presets';
  import { workspaces } from '../state/workspaces.svelte';
  import { fit } from '../ui/fit';
  import CommandLine from './CommandLine.svelte';
  import { feedStatuses } from './health';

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

  let tabRow = $state<HTMLElement>();
  $effect(() => {
    const id = workspaces.activeId;
    const row = tabRow;
    if (!row) return;
    requestAnimationFrame(() =>
      row
        .querySelector(`#tab-${CSS.escape(id)}`)
        ?.scrollIntoView({ block: 'nearest', inline: 'nearest' }),
    );
  });

  function onTabKey(e: KeyboardEvent, index: number) {
    const list = workspaces.workspaces;
    let next: number | null = null;
    if (e.key === 'ArrowRight') next = (index + 1) % list.length;
    else if (e.key === 'ArrowLeft') next = (index - 1 + list.length) % list.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = list.length - 1;
    if (next === null) return;
    e.preventDefault();
    const target = list[next];
    if (!target) return;
    workspaces.activate(target.id);
    document.getElementById(`tab-${target.id}`)?.focus();
  }
</script>

<header class="header">
  <div class="command-slot">
    <CommandLine />
  </div>
  <div class="tabs" role="tablist" aria-label="Workspaces" bind:this={tabRow} {@attach fit}>
    {#each workspaces.workspaces as ws, i (ws.id)}
      <button
        type="button"
        role="tab"
        id="tab-{ws.id}"
        aria-selected={ws.id === workspaces.activeId}
        aria-controls="workspace"
        aria-label={ws.name}
        title={ws.name}
        tabindex={ws.id === workspaces.activeId ? 0 : -1}
        onclick={() => workspaces.activate(ws.id)}
        onkeydown={(e) => onTabKey(e, i)}
      >
        <span data-fit="1">{ws.name}</span><span data-fit-alt="1">{shortName(ws.name)}</span>
      </button>
    {/each}
  </div>
  <time class="clock" datetime={new Date(clock.now).toISOString()}>
    {utcTime(clock.now)} UTC
  </time>
  <div class="health" title={healthSummary}>
    <span class="visually-hidden">{healthSummary}</span>
    <span class="dots" aria-hidden="true">
      {#each feeds as feed (feed.name)}
        <span class="dot" data-state={feed.state}></span>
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
    grid-template-columns: minmax(20rem, 2fr) minmax(0, 1fr) auto auto;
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
  .tabs {
    display: flex;
    align-items: stretch;
    gap: var(--space-1);
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }
  [role='tab'] {
    flex: 0 0 auto;
    padding: 0 var(--space-4);
    background: transparent;
    border: 1px solid var(--rule);
    color: var(--text-2);
  }
  [role='tab']:hover {
    color: var(--amber);
    border-color: var(--amber-dim);
  }
  [role='tab'][aria-selected='true'] {
    background: var(--amber);
    border-color: var(--amber);
    color: var(--on-amber);
    font-weight: 700;
  }
  [role='tab'][aria-selected='true']:focus-visible {
    outline-color: var(--on-amber);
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
    background:
      linear-gradient(45deg, transparent 40%, var(--down) 40% 60%, transparent 60%),
      linear-gradient(-45deg, transparent 40%, var(--down) 40% 60%, transparent 60%);
  }

  @media (max-width: 899px) {
    .header {
      grid-template-columns: minmax(0, 1fr) auto auto;
      grid-auto-rows: calc(var(--bar-h) + 2px);
      row-gap: var(--space-2);
      height: auto;
    }
    .command-slot {
      grid-column: 1 / -1;
    }
  }
</style>
