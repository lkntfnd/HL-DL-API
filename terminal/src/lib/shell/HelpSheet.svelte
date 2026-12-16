<script lang="ts">
  import { onMount } from 'svelte';
  import { KEYWORDS, type Keyword } from '../command/parse';
  import { PANEL_KINDS, panelDef } from '../panels/registry';
  import { ui } from './ui.svelte';

  let closeButton = $state<HTMLButtonElement>();
  onMount(() => closeButton?.focus());

  const keys: [string, string][] = [
    ['Any letter', 'Starts typing in the command line'],
    ['Ctrl K / Cmd K', 'Focus the command line'],
    ['Enter', 'Run the command (GO)'],
    ['Tab', 'Accept the highlighted completion'],
    ['Esc', 'Clear the command line, then return to the panel'],
    ['Alt + arrows', 'Move focus to the next panel in that direction'],
    ['Arrows on a divider', 'Resize panels; Shift for bigger steps'],
    ['?', 'Show or hide this sheet'],
  ];
</script>

<aside class="sheet" aria-labelledby="help-title">
  <header>
    <h2 id="help-title">Keys and functions</h2>
    <button type="button" bind:this={closeButton} onclick={() => (ui.helpOpen = false)}>
      Close
    </button>
  </header>
  <div class="content">
    <section aria-labelledby="help-keys">
      <h3 id="help-keys">Keys</h3>
      <dl>
        {#each keys as [key, action] (key)}
          <dt>{key}</dt>
          <dd>{action}</dd>
        {/each}
      </dl>
    </section>
    <section aria-labelledby="help-commands">
      <h3 id="help-commands">Commands</h3>
      <dl>
        {#each Object.keys(KEYWORDS) as Keyword[] as word (word)}
          <dt>{word}</dt>
          <dd>{KEYWORDS[word]}</dd>
        {/each}
      </dl>
    </section>
    <section aria-labelledby="help-functions">
      <h3 id="help-functions">Functions</h3>
      <p>Type a coin first for functions marked COIN: <kbd>ETH LIQ</kbd>.</p>
      <dl>
        {#each PANEL_KINDS.map(panelDef) as def (def.kind)}
          <dt>{def.mnemonic}</dt>
          <dd>{def.title}{def.symbolScoped ? ' (COIN)' : ''}</dd>
        {/each}
      </dl>
    </section>
  </div>
</aside>

<style>
  .sheet {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: var(--z-sheet);
    display: flex;
    flex-direction: column;
    width: min(100%, 34rem);
    background: var(--panel-raised);
    border-left: 1px solid var(--amber);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: var(--bar-h);
    padding-left: var(--space-4);
    background: var(--amber);
    color: var(--on-amber);
    font-weight: 700;
  }
  header button {
    height: 100%;
    padding: 0 var(--space-5);
    background: transparent;
    border: 0;
    color: var(--on-amber);
    font-weight: 700;
  }
  header button:hover {
    background: var(--on-amber);
    color: var(--amber);
  }
  header button:focus-visible {
    outline-color: var(--on-amber);
  }
  .content {
    overflow: auto;
    padding: var(--space-5) var(--space-6) var(--space-7);
  }
  section + section {
    margin-top: var(--space-7);
  }
  h3 {
    color: var(--amber);
    font-weight: 700;
    margin-bottom: var(--space-4);
  }
  p {
    color: var(--text-2);
    margin-bottom: var(--space-4);
  }
  kbd {
    font: inherit;
    color: var(--amber);
  }
  dl {
    display: grid;
    grid-template-columns: 14ch 1fr;
    gap: var(--space-2) var(--space-5);
    margin: 0;
  }
  dt {
    color: var(--text);
    font-weight: 700;
  }
  dd {
    margin: 0;
    color: var(--text-2);
  }
</style>
