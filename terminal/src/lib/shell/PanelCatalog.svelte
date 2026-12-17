<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import type { PanelKind } from '../panels/registry';
  import { workspaces } from '../state/workspaces.svelte';
  import { bestMatch, catalogEntries, searchCatalog } from './catalog';
  import { modal } from './modal';
  import { ui } from './ui.svelte';

  interface Props {
    /** `inline` fills an empty workspace; `sheet` opens over a workspace that has panels. */
    mode: 'inline' | 'sheet';
    query?: string;
  }

  let { mode, query = '' }: Props = $props();

  const entries = catalogEntries();
  let text = $state(untrack(() => query));
  let active = $state(0);
  let picked = false;
  let input = $state<HTMLInputElement>();
  let root = $state<HTMLElement>();

  const groups = $derived(searchCatalog(entries, text));
  const flat = $derived(groups.flatMap((g) => g.entries));
  const current = $derived(flat[Math.min(active, flat.length - 1)]);
  const optionId = (kind: string) => `catalog-opt-${kind}`;
  const groupId = (i: number) => `catalog-group-${i}`;

  onMount(() => {
    const opener = document.activeElement;
    active = bestMatch(flat, text);
    input?.focus();
    if (mode === 'inline') return;
    return () => {
      const now = document.activeElement;
      if (now !== null && now !== document.body && !root?.contains(now)) return;
      if (opener instanceof HTMLElement && opener.isConnected && opener !== document.body) {
        opener.focus();
      }
    };
  });

  $effect(() => {
    if (!current) return;
    document.getElementById(optionId(current.kind))?.scrollIntoView({ block: 'nearest' });
  });

  async function pick(kind: PanelKind) {
    if (picked) return;
    picked = true;
    workspaces.addPanel(kind, ui.splitDir(workspaces.active.focused));
    ui.catalog = null;
    const id = workspaces.active.focused;
    await tick();
    ui.focusPanel(id);
  }

  function onkeydown(e: KeyboardEvent) {
    const count = flat.length;
    switch (e.key) {
      case 'ArrowDown':
        if (count === 0) return;
        e.preventDefault();
        active = (Math.min(active, count - 1) + 1) % count;
        break;
      case 'ArrowUp':
        if (count === 0) return;
        e.preventDefault();
        active = (Math.min(active, count - 1) - 1 + count) % count;
        break;
      case 'PageDown':
      case 'PageUp': {
        if (count === 0) return;
        e.preventDefault();
        const step = e.key === 'PageDown' ? 6 : -6;
        active = Math.max(0, Math.min(count - 1, active + step));
        break;
      }
      case 'Enter':
        e.preventDefault();
        if (current) void pick(current.kind);
        break;
    }
  }

  function onSectionKey(e: KeyboardEvent) {
    if (e.key !== 'Escape') return;
    if (mode === 'inline' && text === '') return;
    e.preventDefault();
    e.stopPropagation();
    if (mode === 'sheet') ui.catalog = null;
    else text = '';
  }

  function sheet(node: HTMLElement) {
    return mode === 'sheet' ? modal(node) : undefined;
  }
</script>

<svelte:window
  onpointerdown={(e) => {
    if (mode === 'sheet' && !root?.contains(e.target as Node)) ui.catalog = null;
  }}
/>

<section
  class="catalog"
  data-mode={mode}
  role={mode === 'sheet' ? 'dialog' : 'region'}
  aria-modal={mode === 'sheet' ? 'true' : undefined}
  aria-labelledby="catalog-title"
  bind:this={root}
  onkeydown={onSectionKey}
  {@attach sheet}
>
  <header>
    <h2 id="catalog-title">Add a panel to {workspaces.active.name}</h2>
    {#if mode === 'sheet'}
      <button type="button" class="close" onclick={() => (ui.catalog = null)}>Close</button>
    {/if}
  </header>
  {#if mode === 'inline'}
    <p class="lead">
      This workspace is empty. The first function you pick fills it; each one after that splits the
      focused panel. Coin functions follow the amber link group.
    </p>
  {/if}
  <div class="search">
    <label for="catalog-search">Find a function</label>
    <input
      bind:this={input}
      bind:value={text}
      id="catalog-search"
      type="text"
      role="combobox"
      autocomplete="off"
      spellcheck="false"
      placeholder="Mnemonic, name or topic: liq, funding, news"
      aria-autocomplete="list"
      aria-expanded={flat.length > 0}
      aria-controls="catalog-list"
      aria-activedescendant={current ? optionId(current.kind) : undefined}
      aria-describedby="catalog-hint"
      oninput={() => (active = bestMatch(flat, text))}
      {onkeydown}
    />
    <span id="catalog-hint" class="hint">Up and Down move, Enter adds.</span>
  </div>
  <div
    class="list"
    id="catalog-list"
    role="listbox"
    aria-label="Functions"
    hidden={flat.length === 0}
  >
    {#each groups as group, gi (group.group)}
      <div class="group" role="group" aria-labelledby={groupId(gi)}>
        <h3 id={groupId(gi)} role="presentation">{group.group}</h3>
        {#each group.entries as entry (entry.kind)}
          <!-- The search field owns the keyboard path (combobox with aria-activedescendant). -->
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            class="option"
            id={optionId(entry.kind)}
            role="option"
            tabindex="-1"
            aria-selected={current?.kind === entry.kind}
            onpointerdown={(e) => e.preventDefault()}
            onclick={() => void pick(entry.kind)}
          >
            <span class="mnemonic">{entry.mnemonic}</span>
            <span class="title">{entry.title}{entry.coin ? ' (COIN)' : ''}</span>
            {#if entry.description !== entry.title}
              <span class="description">{entry.description}</span>
            {/if}
          </div>
        {/each}
      </div>
    {/each}
  </div>
  {#if flat.length === 0}
    <p class="none">
      No function matches {text}. Try a mnemonic such as LIQ or a word such as whale.
    </p>
  {/if}
  <p class="visually-hidden" role="status">
    {flat.length === 1 ? '1 function' : `${flat.length} functions`}
  </p>
</section>

<style>
  .catalog {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--panel);
  }
  .catalog[data-mode='inline'] {
    flex: 1 1 auto;
    border: 1px solid var(--rule);
  }
  .catalog[data-mode='sheet'] {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: var(--z-sheet);
    width: min(100%, 40rem);
    background: var(--panel-raised);
    border-left: 1px solid var(--amber);
  }
  header {
    display: flex;
    flex: 0 0 auto;
    align-items: center;
    justify-content: space-between;
    min-height: max(var(--bar-h), 24px);
    padding-left: var(--space-4);
    background: var(--amber);
    color: var(--on-amber);
    font-weight: 700;
  }
  .close {
    align-self: stretch;
    padding: 0 var(--space-5);
    background: transparent;
    border: 0;
    color: var(--on-amber);
    font-weight: 700;
  }
  .close:hover {
    background: var(--on-amber);
    color: var(--amber);
  }
  .close:focus-visible {
    outline-color: var(--on-amber);
  }
  .lead {
    max-width: 70ch;
    padding: var(--space-5) var(--space-4) 0;
    color: var(--text-2);
  }
  .search {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-5);
    padding: var(--space-5) var(--space-4);
    border-bottom: 1px solid var(--rule);
  }
  label {
    color: var(--amber);
    font-weight: 700;
  }
  input {
    flex: 1 1 18rem;
    min-width: 0;
    max-width: 36rem;
    height: 24px;
    padding: 0 var(--space-3);
    background: var(--ground);
    border: 1px solid var(--rule-strong);
    color: var(--text);
  }
  .catalog[data-mode='sheet'] input {
    border-color: var(--text-3);
  }
  input::placeholder {
    color: var(--text-3);
  }
  input:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -1px;
    border-color: var(--focus);
  }
  .hint {
    color: var(--text-3);
    font-size: var(--fs-2);
  }
  .list[hidden] {
    display: none;
  }
  .list {
    flex: 1 1 auto;
    min-height: 0;
    overflow: auto;
    padding: var(--space-4) var(--space-4) var(--space-6);
  }
  .catalog[data-mode='inline'] .list {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 22rem), 1fr));
    align-content: start;
    gap: var(--space-5) var(--space-6);
  }
  .catalog[data-mode='sheet'] .group + .group {
    margin-top: var(--space-5);
  }
  h3 {
    padding-bottom: var(--space-2);
    margin-bottom: var(--space-2);
    border-bottom: 1px solid var(--rule);
    color: var(--amber);
    font-weight: 700;
  }
  .option {
    display: grid;
    grid-template-columns: 8ch minmax(0, 1fr);
    column-gap: var(--space-4);
    padding: var(--space-2) var(--space-3);
    color: var(--text);
    cursor: pointer;
  }
  .option:hover {
    background: var(--panel-raised);
  }
  .catalog[data-mode='sheet'] .option:hover {
    background: var(--amber-wash);
  }
  .option[aria-selected='true'] {
    background: var(--amber);
    color: var(--on-amber);
  }
  .mnemonic {
    font-weight: 700;
  }
  .description {
    grid-column: 2;
    color: var(--text-2);
    font-size: var(--fs-2);
  }
  .option[aria-selected='true'] .description {
    color: inherit;
  }
  .none {
    padding: var(--space-4);
    color: var(--text-2);
  }
  @media (forced-colors: active) {
    .option[aria-selected='true'] {
      outline: 2px solid Highlight;
      outline-offset: -2px;
    }
  }
</style>
