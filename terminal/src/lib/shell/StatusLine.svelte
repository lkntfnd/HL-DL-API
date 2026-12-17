<script lang="ts">
  import { tick } from 'svelte';
  import { stream } from '../api/stream.svelte';
  import { clock } from '../data/clock.svelte';
  import { useResource } from '../data/resource.svelte';
  import { age } from '../format';
  import { workspaces } from '../state/workspaces.svelte';
  import { feedStatuses, outageSummary, outageText } from './health';
  import { ui } from './ui.svelte';

  const status = useResource(() => ({ endpoint: '/api/status.json' }), { everyMs: 15_000 });
  const health = useResource(() => ({ endpoint: '/health' }), { everyMs: 10_000 });
  const feeds = $derived(feedStatuses(health.data?.feeds ?? [], clock.now));
  const outages = $derived(outageText(feeds));
  const outageShort = $derived(outageSummary(feeds));
  let openDetail = $state<'stream' | 'feeds' | null>(null);

  const streamText = $derived.by(() => {
    const s = stream.status;
    switch (s.phase) {
      case 'idle':
        return 'STREAM IDLE';
      case 'connecting':
        return 'STREAM CONNECTING';
      case 'open':
        return `STREAM LIVE ${s.topics.length} ${s.topics.length === 1 ? 'TOPIC' : 'TOPICS'}`;
      case 'waiting':
        return `STREAM RETRY ${Math.max(0, Math.ceil((s.until - clock.now) / 1000))}s: ${s.reason}`;
      case 'unauthorized':
        return 'STREAM REFUSED: key not accepted';
    }
  });
  const streamDetail = $derived(
    stream.status.phase === 'open' ? stream.status.topics.join(', ').toUpperCase() : null,
  );
  const streamTone = $derived(
    stream.status.phase === 'open' ? 'ok' : stream.status.phase === 'idle' ? 'quiet' : 'warn',
  );
  async function undo() {
    const id = workspaces.undoClose();
    await tick();
    if (id === null) ui.focusCommand();
    else document.getElementById(`tab-${id}`)?.focus();
  }

  function dismiss() {
    workspaces.dismissNotice();
    ui.focusCommand();
  }

  const budget = $derived.by(() => {
    const data = status.data;
    if (!data) return status.error ? 'HL BUDGET unknown' : 'HL BUDGET --';
    return `HL BUDGET ${data.hl_budget_remaining}/${data.hl_budget_per_min} PER MIN`;
  });
</script>

{#snippet disclosure(id: 'stream' | 'feeds', short: string, full: string | null, tone: string)}
  {#if full}
    <span class="item shrink">
      <button
        type="button"
        class="disclose"
        data-tone={tone}
        aria-expanded={openDetail === id}
        aria-controls="status-{id}"
        onclick={() => (openDetail = openDetail === id ? null : id)}
        onblur={() => (openDetail = null)}
        onkeydown={(e) => {
          if (e.key === 'Escape' && openDetail === id) {
            e.stopPropagation();
            openDetail = null;
          }
        }}
      >
        {short}
      </button>
      <span id="status-{id}" class="detail" hidden={openDetail !== id}>{full}</span>
    </span>
  {:else}
    <span class="item shrink" data-tone={tone}>{short}</span>
  {/if}
{/snippet}

<footer class="status-line">
  {@render disclosure('stream', streamText, streamDetail, streamTone)}
  {#if outages && outageShort}
    {@render disclosure('feeds', outageShort, outages, 'warn')}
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
  <div
    class="item notice"
    class:visually-hidden={!workspaces.notice}
    role="presentation"
    onmouseenter={() => workspaces.pauseNotice()}
    onmouseleave={() => workspaces.resumeNotice()}
    onfocusin={() => workspaces.pauseNotice()}
    onfocusout={() => workspaces.resumeNotice()}
  >
    <span class="text" data-tone="warn" role="status">{workspaces.notice ?? ''}</span>
    {#if workspaces.notice}
      {#if workspaces.undoable}
        <button type="button" onclick={undo}>Undo</button>
      {/if}
      <button type="button" onclick={dismiss}>Dismiss</button>
    {/if}
  </div>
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
    position: relative;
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
  }
  .item {
    flex: 0 0 auto;
  }
  .shrink,
  .notice {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .disclose {
    max-width: 100%;
    padding: 0;
    border: 0;
    font: inherit;
    overflow: hidden;
    text-overflow: ellipsis;
    cursor: pointer;
  }
  .detail {
    position: absolute;
    bottom: 100%;
    left: 0;
    right: 0;
    z-index: var(--z-listbox);
    padding: var(--space-2) var(--space-4);
    background: var(--panel-raised);
    border-top: 1px solid var(--rule-strong);
    color: var(--text);
    white-space: normal;
  }
  .detail[hidden] {
    display: none;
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
  [data-tone='ok'] {
    color: var(--amber);
  }
  [data-tone='warn'] {
    color: var(--text);
    text-decoration: underline;
    text-decoration-color: var(--amber);
    text-underline-offset: 3px;
  }
  .notice {
    display: flex;
    align-items: center;
  }
  .notice .text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  button {
    min-height: 24px;
    background: transparent;
    color: inherit;
  }
  .notice button {
    flex: 0 0 auto;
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
    .notice {
      flex: 1 1 100%;
      white-space: normal;
    }
  }
</style>
