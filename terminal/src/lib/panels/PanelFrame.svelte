<script lang="ts">
  import type { Snippet } from 'svelte';
  import { untrack } from 'svelte';
  import { stream } from '../api/stream.svelte';
  import { clock } from '../data/clock.svelte';
  import { age } from '../format';
  import { flashes } from '../state/flash.svelte';
  import { LINK_COLORS, LINK_LETTER, type LinkColor } from '../state/links';
  import type { PanelInstance } from '../state/workspace';
  import { workspaces } from '../state/workspaces.svelte';
  import Icon from '../ui/Icon.svelte';
  import type { BodyState } from './frame';
  import { panelDef } from './registry';
  import SettingsEditor from './SettingsEditor.svelte';

  interface Props {
    panel: PanelInstance;
    symbol: string | null;
    focused: boolean;
    body: BodyState;
    updated?: number | null;
    stale?: boolean;
    controls?: Snippet;
    children?: Snippet;
  }

  let {
    panel,
    symbol,
    focused,
    body,
    updated = null,
    stale = false,
    controls,
    children,
  }: Props = $props();

  const def = $derived(panelDef(panel.kind));
  const titleId = $derived(`panel-title-${panel.id}`);
  const hasSettings = $derived(
    Object.values(def.fields as Record<string, { hidden?: boolean }>).some((f) => !f.hidden),
  );
  let settingsOpen = $state(false);

  const streamDown = $derived(def.topics.length > 0 && stream.status.phase !== 'open');

  const status = $derived.by((): { text: string; tone: 'ok' | 'warn' | 'bad' | 'quiet' } => {
    switch (body.kind) {
      case 'loading':
        return { text: 'LOADING', tone: 'quiet' };
      case 'warming':
        return { text: 'WARMING UP', tone: 'warn' };
      case 'error':
        return { text: 'ERROR', tone: 'bad' };
      case 'no-symbol':
        return { text: 'NO COIN', tone: 'warn' };
    }
    if (streamDown) {
      return {
        text: stream.status.phase === 'unauthorized' ? 'STREAM REFUSED' : 'RECONNECTING',
        tone: 'warn',
      };
    }
    if (stale) return { text: `STALE ${age(updated, clock.now)}`, tone: 'warn' };
    if (def.topics.length > 0) return { text: 'LIVE', tone: 'ok' };
    if (updated !== null) return { text: age(updated, clock.now), tone: 'quiet' };
    return { text: '', tone: 'quiet' };
  });

  const flashSeq = $derived(symbol === null ? 0 : (flashes.seq[symbol] ?? 0));
  let seen = untrack(() => ({ symbol, seq: flashSeq }));
  let flashing = $state(false);
  $effect(() => {
    const now = { symbol, seq: flashSeq };
    const fresh = now.symbol === seen.symbol && now.seq !== seen.seq;
    seen = now;
    if (!fresh) return;
    flashing = true;
    const timer = setTimeout(() => (flashing = false), 700);
    return () => clearTimeout(timer);
  });

  function cycleLink() {
    const order: (LinkColor | null)[] = [...LINK_COLORS, null];
    const next = order[(order.indexOf(panel.link) + 1) % order.length] ?? null;
    workspaces.setLink(next, panel.id);
  }

  const linkLabel = $derived(
    panel.link === null ? 'Not linked' : `Linked to the ${panel.link} group`,
  );
</script>

<section
  class="panel"
  class:focused
  aria-labelledby={titleId}
  onpointerdowncapture={() => workspaces.focus(panel.id)}
  onfocusin={() => workspaces.focus(panel.id)}
>
  <header class="bar" class:flashing>
    <h2 id={titleId}>
      <span class="mnemonic">{def.mnemonic}</span>
      <span class="title">{def.title}</span>
    </h2>
    {#if def.symbolScoped || symbol !== null}
      <span class="symbol" class:missing={symbol === null && !def.allCoinsWithoutSymbol}>
        {symbol ?? (def.allCoinsWithoutSymbol ? 'ALL COINS' : 'NO COIN')}
      </span>
    {/if}
    <button
      type="button"
      class="chip"
      data-link={panel.link ?? 'none'}
      aria-label="{linkLabel}. Change link group"
      title="{linkLabel}. Click to change"
      onclick={cycleLink}
    >
      {panel.link ? LINK_LETTER[panel.link] : '-'}
    </button>
    {#if controls}
      <div class="controls">{@render controls()}</div>
    {/if}
    <span class="status" data-tone={status.tone}>{status.text}</span>
    <div class="actions">
      <button
        type="button"
        aria-label="Settings for {def.mnemonic}"
        aria-expanded={settingsOpen}
        disabled={!hasSettings}
        onclick={() => (settingsOpen = !settingsOpen)}
      >
        <Icon name="settings" />
      </button>
      <button
        type="button"
        aria-label="Split {def.mnemonic}, new panel to the right"
        onclick={() => workspaces.split('row', panel.id)}
      >
        <Icon name="split-right" />
      </button>
      <button
        type="button"
        aria-label="Split {def.mnemonic}, new panel below"
        onclick={() => workspaces.split('col', panel.id)}
      >
        <Icon name="split-below" />
      </button>
      <button
        type="button"
        aria-label="Close {def.mnemonic}"
        onclick={() => workspaces.close(panel.id)}
      >
        <Icon name="close" />
      </button>
    </div>
  </header>
  <div class="body" id="panel-body-{panel.id}" tabindex="-1">
    {#if settingsOpen}
      <SettingsEditor {panel} onclose={() => (settingsOpen = false)} />
    {:else if body.kind === 'ready'}
      {@render children?.()}
    {:else}
      <div class="state" data-kind={body.kind}>
        {#if body.kind === 'loading'}
          <p>Loading {body.what}.</p>
        {:else if body.kind === 'empty'}
          <p>{body.message}</p>
        {:else if body.kind === 'warming'}
          <p>{body.message}</p>
        {:else if body.kind === 'no-symbol'}
          <p>No coin selected. Type a coin and press Enter, for example <kbd>BTC</kbd>.</p>
        {:else if body.kind === 'error'}
          <p>{body.message}</p>
          {#if body.retry}
            <button type="button" class="retry" onclick={body.retry}>Retry now</button>
          {/if}
        {/if}
      </div>
    {/if}
  </div>
</section>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    background: var(--panel);
    border: 1px solid var(--rule);
  }
  .panel.focused {
    border-color: var(--amber-dim);
  }

  .bar {
    --focus: var(--amber);
    display: flex;
    align-items: center;
    gap: var(--space-4);
    flex: 0 0 auto;
    height: var(--bar-h);
    padding: 0 0 0 var(--space-4);
    background: var(--amber-wash);
    color: var(--amber);
    white-space: nowrap;
    overflow: hidden;
  }
  .focused .bar {
    --focus: var(--on-amber);
    background: var(--amber);
    color: var(--on-amber);
  }
  .bar.flashing {
    --focus: var(--on-amber);
    background: var(--text);
    color: var(--on-amber);
  }

  h2 {
    display: flex;
    flex-shrink: 100;
    gap: var(--space-4);
    min-width: 7ch;
    overflow: hidden;
  }
  .mnemonic {
    font-weight: 700;
  }
  .title {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .symbol {
    font-weight: 700;
    padding: 0 var(--space-3);
    border: 1px solid currentColor;
    line-height: calc(var(--bar-h) - 6px);
  }
  .symbol.missing {
    font-weight: 400;
    border-style: dashed;
  }

  button {
    display: inline-grid;
    place-items: center;
    background: transparent;
    border: 0;
    color: inherit;
    padding: 0;
  }
  button:focus-visible {
    outline-offset: -2px;
  }

  .chip {
    min-width: 1.5rem;
    height: calc(var(--bar-h) - 6px);
    padding: 0 var(--space-2);
    font-weight: 700;
    border: 1px solid currentColor;
  }
  .chip[data-link='amber'] {
    background: var(--link-amber);
    color: var(--on-amber);
    border-color: var(--on-amber);
  }
  .chip[data-link='cyan'] {
    background: var(--link-cyan);
    color: var(--on-amber);
    border-color: var(--on-amber);
  }
  .chip[data-link='magenta'] {
    background: var(--link-magenta);
    color: var(--on-amber);
    border-color: var(--on-amber);
  }
  .chip[data-link='lime'] {
    background: var(--link-lime);
    color: var(--on-amber);
    border-color: var(--on-amber);
  }

  .controls {
    display: flex;
    flex-shrink: 1;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .symbol,
  .chip,
  .actions {
    flex-shrink: 0;
  }

  .status {
    flex-shrink: 0;
    margin-left: auto;
    font-size: var(--fs-2);
  }
  .status[data-tone='bad'] {
    font-weight: 700;
  }
  .status[data-tone='warn'] {
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  .actions {
    display: flex;
    height: 100%;
  }
  .actions button {
    width: var(--bar-h);
    height: 100%;
  }
  .actions button:hover:not(:disabled) {
    background: var(--on-amber);
    color: var(--amber);
  }
  .actions button:disabled {
    opacity: 0.4;
  }

  .body {
    position: relative;
    flex: 1 1 auto;
    min-height: 0;
    overflow: auto;
    contain: inline-size;
  }
  .body:focus-visible {
    outline-offset: -2px;
  }

  .state {
    display: grid;
    gap: var(--space-4);
    justify-items: start;
    padding: var(--space-5);
    color: var(--text-2);
    max-width: 48ch;
  }
  .state[data-kind='error'] p {
    color: var(--text);
  }
  kbd {
    font: inherit;
    color: var(--amber);
  }
  .retry {
    height: var(--bar-h);
    padding: 0 var(--space-5);
    border: 1px solid var(--amber);
    color: var(--amber);
  }
  .retry:hover {
    background: var(--amber);
    color: var(--on-amber);
  }
</style>
