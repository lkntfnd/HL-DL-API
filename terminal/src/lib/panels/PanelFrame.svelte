<script lang="ts">
  import type { Snippet } from 'svelte';
  import { tick, untrack } from 'svelte';
  import { stream } from '../api/stream.svelte';
  import { clock } from '../data/clock.svelte';
  import { age } from '../format';
  import { flashes } from '../state/flash.svelte';
  import { LINK_COLORS, LINK_LETTER, type LinkColor } from '../state/links';
  import type { PanelInstance } from '../state/workspace';
  import { workspaces } from '../state/workspaces.svelte';
  import { ui } from '../shell/ui.svelte';
  import { fit } from '../ui/fit';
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
    /** Title-bar controls. Items may drop whole with data-fit from 2 up; step 1 is the frame's own status. */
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
  let settingsButton = $state<HTMLButtonElement>();
  let scrolls = $state(false);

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

  const announcement = $derived.by(() => {
    if (body.kind === 'loading') return `${def.mnemonic} loading.`;
    if (body.kind === 'warming') return `${def.mnemonic} warming up.`;
    const settled = body.kind === 'ready' || body.kind === 'empty';
    return settled && stale ? `${def.mnemonic} data is stale.` : '';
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

  async function split(dir: 'row' | 'col') {
    workspaces.split(dir, panel.id);
    await tick();
    ui.focusPanel(workspaces.active.focused);
  }

  async function close() {
    if (!workspaces.close(panel.id)) return;
    await tick();
    ui.focusPanel(workspaces.active.focused);
  }

  async function closeSettings() {
    settingsOpen = false;
    await tick();
    settingsButton?.focus();
  }

  function scrollable(node: HTMLElement) {
    const measure = () => {
      scrolls = node.scrollHeight > node.clientHeight || node.scrollWidth > node.clientWidth;
    };
    const sizes = new ResizeObserver(measure);
    const watch = () => {
      sizes.disconnect();
      sizes.observe(node);
      for (const child of node.children) sizes.observe(child);
      measure();
    };
    const children = new MutationObserver(watch);
    children.observe(node, { childList: true });
    watch();
    return () => {
      sizes.disconnect();
      children.disconnect();
    };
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
  <header class="bar" class:flashing {@attach fit}>
    <h2 id={titleId} title="{def.mnemonic} {def.title}">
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
      <div class="controls" data-fit-box>{@render controls()}</div>
    {/if}
    <span
      class="status"
      data-tone={status.tone}
      data-fit={status.tone === 'ok' || status.tone === 'quiet' ? 1 : undefined}
    >
      {status.text}
    </span>
    <div class="actions">
      <button
        type="button"
        bind:this={settingsButton}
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
        onclick={() => split('row')}
      >
        <Icon name="split-right" />
      </button>
      <button
        type="button"
        aria-label="Split {def.mnemonic}, new panel below"
        onclick={() => split('col')}
      >
        <Icon name="split-below" />
      </button>
      <button type="button" aria-label="Close {def.mnemonic}" onclick={close}>
        <Icon name="close" />
      </button>
    </div>
  </header>
  <p class="visually-hidden" role="status">{announcement}</p>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    class="body"
    id="panel-body-{panel.id}"
    role="region"
    aria-labelledby={titleId}
    tabindex={scrolls ? 0 : -1}
    {@attach scrollable}
  >
    {#if settingsOpen}
      <SettingsEditor {panel} onclose={closeSettings} />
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
          <p role="alert">{body.message}</p>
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
    height: max(var(--bar-h), 24px);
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

  /* The title wraps onto a clipped second line when it does not fit, so it shows whole or not at all. */
  h2 {
    display: flex;
    flex-wrap: wrap;
    flex-shrink: 100;
    column-gap: var(--space-4);
    min-width: 7ch;
    height: calc(1em * var(--lh));
    overflow: hidden;
  }
  .mnemonic {
    font-weight: 700;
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
    position: relative;
    min-width: 24px;
    height: calc(var(--bar-h) - 6px);
    padding: 0 var(--space-2);
    font-weight: 700;
    border: 1px solid currentColor;
  }
  .chip::after {
    content: '';
    position: absolute;
    inset: -4px 0;
  }
  .chip:not([data-link='none']):focus-visible {
    outline-color: var(--on-amber);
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
  .status:global([data-fit-hidden]) + .actions {
    margin-left: auto;
  }
  .actions button {
    width: max(var(--bar-h), 24px);
    height: 100%;
  }
  .actions button:hover:not(:disabled) {
    background: var(--on-amber);
    color: var(--amber);
  }
  .actions button:hover:focus-visible {
    outline-color: var(--amber);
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
    scroll-padding-top: calc(var(--bar-h) + var(--row-h));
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
  .retry:hover:focus-visible {
    outline-color: var(--on-amber);
  }
  @media (pointer: coarse) {
    .retry {
      height: 44px;
    }
  }
</style>
