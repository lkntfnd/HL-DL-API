<script lang="ts">
  import { tick } from 'svelte';
  import { stream } from '../api/stream.svelte';
  import { clock } from '../data/clock.svelte';
  import { useResource } from '../data/resource.svelte';
  import { age } from '../format';
  import { workspaces } from '../state/workspaces.svelte';
  import { feedStatuses, outageText } from './health';
  import { ui } from './ui.svelte';

  const status = useResource(() => ({ endpoint: '/api/status.json' }), { everyMs: 15_000 });
  const health = useResource(() => ({ endpoint: '/health' }), { everyMs: 10_000 });
  const outages = $derived(outageText(feedStatuses(health.data?.feeds ?? [], clock.now)));

  const streamText = $derived.by(() => {
    const s = stream.status;
    switch (s.phase) {
      case 'idle':
        return 'STREAM IDLE';
      case 'connecting':
        return 'STREAM CONNECTING';
      case 'open':
        return `STREAM LIVE ${s.topics.join(',').toUpperCase()}`;
      case 'waiting':
        return `STREAM RETRY ${Math.max(0, Math.ceil((s.until - clock.now) / 1000))}s: ${s.reason}`;
      case 'unauthorized':
        return 'STREAM REFUSED: key not accepted';
    }
  });
  const streamTone = $derived(
    stream.status.phase === 'open' ? 'ok' : stream.status.phase === 'idle' ? 'quiet' : 'warn',
  );
  async function undo() {
    const id = workspaces.undoClose();
    if (id === null) return;
    await tick();
    document.getElementById(`tab-${id}`)?.focus();
  }

  const budget = $derived.by(() => {
    const data = status.data;
    if (!data) return status.error ? 'HL BUDGET unknown' : 'HL BUDGET --';
    return `HL BUDGET ${data.hl_budget_remaining}/${data.hl_budget_per_min} PER MIN`;
  });
</script>

<footer class="status-line">
  <span class="item" data-tone={streamTone}>{streamText}</span>
  {#if outages}
    <span class="item" data-tone="warn">{outages}</span>
  {/if}
  <span class="item">{stream.eventsPerSecond.toFixed(1)} EV/S</span>
  <span class="item">
    LAST EVENT {stream.lastEventAt === null ? '--' : `${age(stream.lastEventAt, clock.now)} AGO`}
  </span>
  {#if stream.skipped > 0}
    <span class="item" data-tone="warn">SKIPPED {stream.skipped} (client fell behind)</span>
  {/if}
  <span class="item">{budget}</span>
  {#if status.data}
    <span class="item">SERVER {status.data.status.toUpperCase()} v{status.data.version}</span>
  {/if}
  <span
    class="item notice"
    data-tone="warn"
    role="status"
    onmouseenter={() => workspaces.pauseUndo()}
    onmouseleave={() => workspaces.resumeUndo()}
    onfocusin={() => workspaces.pauseUndo()}
    onfocusout={() => workspaces.resumeUndo()}
  >
    {#if workspaces.notice}
      {workspaces.notice}
      {#if workspaces.undoable}
        <button type="button" onclick={undo}>Undo</button>
      {/if}
      <button type="button" onclick={() => workspaces.dismissNotice()}>Dismiss</button>
    {/if}
  </span>
  <a
    class="item attribution"
    href="https://www.tradingview.com/"
    target="_blank"
    rel="noopener noreferrer"
  >
    CHARTS BY TRADINGVIEW
  </a>
  <button
    type="button"
    class="item hint"
    aria-expanded={ui.helpOpen}
    onclick={() => (ui.helpOpen = !ui.helpOpen)}
  >
    ? KEYS
  </button>
</footer>

<style>
  .status-line {
    display: flex;
    align-items: center;
    gap: var(--space-6);
    height: max(var(--bar-h), 24px);
    padding: 0 var(--space-4);
    background: var(--ground);
    border-top: 1px solid var(--rule);
    color: var(--text-2);
    font-size: var(--fs-2);
    white-space: nowrap;
    overflow: hidden;
  }
  .attribution {
    margin-left: auto;
    color: var(--text-3);
    text-decoration: none;
  }
  .attribution:hover,
  .attribution:focus-visible {
    color: var(--amber);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .item[data-tone='ok'] {
    color: var(--amber);
  }
  .item[data-tone='warn'] {
    color: var(--text);
    text-decoration: underline;
    text-decoration-color: var(--amber);
    text-underline-offset: 3px;
  }
  .notice:empty {
    display: none;
  }
  button {
    min-height: 24px;
    background: transparent;
    color: inherit;
  }
  .notice button {
    margin-left: var(--space-3);
    padding: 0 var(--space-3);
    border: 1px solid var(--rule-strong);
    color: var(--text);
  }
  .hint {
    padding: 0 var(--space-2);
    border: 0;
    color: var(--text-3);
  }
  .hint:hover,
  .hint[aria-expanded='true'] {
    color: var(--amber);
  }

  @media (max-width: 899px) {
    .status-line {
      flex-wrap: wrap;
      row-gap: 0;
      height: auto;
      min-height: max(var(--bar-h), 24px);
    }
  }
</style>
