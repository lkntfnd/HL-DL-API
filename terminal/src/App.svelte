<script lang="ts">
  import { tick } from 'svelte';
  import type { Direction } from './lib/state/layout';
  import { auth } from './lib/state/auth.svelte';
  import { workspaces } from './lib/state/workspaces.svelte';
  import Header from './lib/shell/Header.svelte';
  import HelpSheet from './lib/shell/HelpSheet.svelte';
  import KeyGate from './lib/shell/KeyGate.svelte';
  import LayoutView from './lib/shell/LayoutView.svelte';
  import StatusLine from './lib/shell/StatusLine.svelte';
  import { ui } from './lib/shell/ui.svelte';

  workspaces.load();
  auth.restore();

  const ARROWS: Record<string, Direction> = {
    ArrowLeft: 'left',
    ArrowRight: 'right',
    ArrowUp: 'up',
    ArrowDown: 'down',
  };

  function editable(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    return (
      target.isContentEditable ||
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      target instanceof HTMLSelectElement
    );
  }

  async function onkeydown(e: KeyboardEvent) {
    if (auth.state.phase !== 'signed-in' || ui.keyPrompt) return;
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      ui.focusCommand();
      return;
    }
    if (e.key === 'Escape' && ui.helpOpen) {
      ui.helpOpen = false;
      ui.focusPanel(workspaces.active.focused);
      return;
    }
    if (editable(e.target)) return;
    const direction = ARROWS[e.key];
    if (e.altKey && !e.ctrlKey && !e.metaKey && direction) {
      e.preventDefault();
      workspaces.moveFocus(direction);
      await tick();
      ui.focusPanel(workspaces.active.focused);
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === '?') {
      e.preventDefault();
      ui.helpOpen = !ui.helpOpen;
      return;
    }
    if (e.key.length === 1 && e.key !== ' ') ui.focusCommand();
  }
</script>

<svelte:window {onkeydown} />

{#if auth.state.phase === 'signed-out'}
  <KeyGate />
{:else if ui.keyPrompt}
  <KeyGate changing oncancel={() => (ui.keyPrompt = false)} />
{:else}
  <div class="app">
    <Header />
    <main class="workspace">
      <div
        id="workspace"
        class="tabpanel"
        role="tabpanel"
        aria-labelledby="tab-{workspaces.active.id}"
      >
        {#key workspaces.active.id}
          <LayoutView node={workspaces.active.root} path={[]} ws={workspaces.active} />
        {/key}
      </div>
      {#if ui.helpOpen}
        <HelpSheet />
      {/if}
    </main>
    <StatusLine />
  </div>
{/if}

<style>
  .app {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    height: 100%;
  }
  .workspace {
    position: relative;
    display: flex;
    min-width: 0;
    min-height: 0;
    padding: var(--space-1);
  }
  .tabpanel {
    display: flex;
    flex: 1 1 auto;
    min-width: 0;
    min-height: 0;
  }
</style>
