<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { quintOut } from 'svelte/easing';
  import type { TransitionConfig } from 'svelte/transition';
  import Onboarding from './lib/onboarding/Onboarding.svelte';
  import SettingsView from './lib/settings/SettingsView.svelte';
  import type { Direction } from './lib/state/layout';
  import { stream } from './lib/api/stream.svelte';
  import { auth } from './lib/state/auth.svelte';
  import { announceFired } from './lib/state/price-alert-actions';
  import { priceAlerts } from './lib/state/price-alerts.svelte';
  import { readPrefs } from './lib/state/prefs';
  import { workspaces } from './lib/state/workspaces.svelte';
  import Header from './lib/shell/Header.svelte';
  import HelpSheet from './lib/shell/HelpSheet.svelte';
  import KeyGate from './lib/shell/KeyGate.svelte';
  import LayoutView from './lib/shell/LayoutView.svelte';
  import PanelCatalog from './lib/shell/PanelCatalog.svelte';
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
  const SETTINGS = 'settings';
  const SLIDE_MS = 260;
  const SLIDE_PCT = 6;

  function editable(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    return (
      target.isContentEditable ||
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      target instanceof HTMLSelectElement
    );
  }

  const signedIn = $derived(auth.state.phase === 'signed-in');
  const gated = $derived(!signedIn || ui.keyPrompt);
  $effect(() => {
    if (!signedIn) return;
    const stop = priceAlerts.start();
    const off = stream.on('price_alert', announceFired);
    return () => {
      stop();
      off();
    };
  });
  $effect(() => {
    if (signedIn && stream.status.phase === 'open') untrack(() => void priceAlerts.refresh());
  });
  let wasGated = untrack(() => gated);
  let onboardingChecked = false;
  $effect(() => {
    const leaving = wasGated && !gated;
    wasGated = gated;
    if (!gated && !onboardingChecked) {
      onboardingChecked = true;
      if (!readPrefs().onboarded) ui.onboardingOpen = true;
    }
    if (leaving && !ui.onboardingOpen) {
      void tick().then(() => {
        ui.focusCommand();
        if (document.activeElement === document.body) ui.focusPanel(workspaces.active.focused);
      });
    }
  });

  $effect(() => {
    if (!ui.catalog || ui.settingsOpen || workspaces.active.root) return;
    ui.catalog = null;
    void tick().then(() => document.getElementById('catalog-search')?.focus());
  });

  // The view is a one-item keyed list so the outgoing item keeps its own key while it slides out.
  const viewKey = $derived(ui.settingsOpen ? SETTINGS : workspaces.activeId);
  const indexOf = (key: string) =>
    key === SETTINGS
      ? workspaces.workspaces.length
      : workspaces.workspaces.findIndex((w) => w.id === key);
  let shown = untrack(() => ({ key: viewKey, index: indexOf(viewKey) }));
  let travel = 1;
  let switchedAt = 0;
  let instant = false;

  /** +1 when the new view sits right of the old one, -1 when left; settled once per switch. */
  function direction(): number {
    const key = viewKey;
    if (key !== shown.key) {
      const was = indexOf(shown.key);
      const index = indexOf(key);
      travel = index >= (was === -1 ? shown.index : was) ? 1 : -1;
      shown = { key, index };
      const now = performance.now();
      // A switch during a running slide cuts straight over, so views never stack up.
      instant = now - switchedAt < SLIDE_MS;
      switchedAt = now;
    }
    return travel;
  }

  const reducedMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  function slideIn(node: HTMLElement): TransitionConfig {
    const d = direction();
    node.inert = false;
    if (instant || reducedMotion()) return { duration: 0 };
    return {
      duration: SLIDE_MS,
      easing: quintOut,
      css: (t, u) => `transform: translateX(${u * d * SLIDE_PCT}%); opacity: ${t};`,
    };
  }

  function slideOut(node: HTMLElement): TransitionConfig {
    const d = direction();
    node.inert = true;
    if (instant || reducedMotion()) return { duration: 0 };
    return {
      duration: SLIDE_MS,
      easing: quintOut,
      css: (t, u) => `transform: translateX(${-u * d * SLIDE_PCT}%); opacity: ${t * t};`,
    };
  }

  async function onkeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || gated) return;
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      ui.focusCommand(true);
      return;
    }
    if (e.key === 'Escape' && ui.helpOpen) {
      ui.helpOpen = false;
      return;
    }
    if (editable(e.target)) return;
    if (e.key === 'Escape' && ui.settingsOpen) {
      ui.closeSettings();
      await tick();
      document.getElementById(`tab-${workspaces.activeId}`)?.focus();
      return;
    }
    const direction = ARROWS[e.key];
    if (e.altKey && !e.ctrlKey && !e.metaKey && direction && !ui.settingsOpen) {
      e.preventDefault();
      workspaces.moveFocus(direction);
      await tick();
      ui.focusPanel(workspaces.active.focused);
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey || !ui.singleKeys) return;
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
    <h1 class="visually-hidden">HL-DL-API terminal</h1>
    <Header />
    <main class="workspace">
      <div id="workspace" class="tabpanel" role="tabpanel" aria-labelledby="tab-{viewKey}">
        {#each [viewKey] as key (key)}
          {@const ws = workspaces.workspaces.find((w) => w.id === key)}
          <div class="view" in:slideIn out:slideOut>
            {#if key === SETTINGS}
              <SettingsView />
            {:else if ws?.root}
              <LayoutView node={ws.root} path={[]} {ws} />
            {:else if ws}
              <PanelCatalog mode="inline" />
            {/if}
          </div>
        {/each}
      </div>
      {#if ui.catalog && !ui.settingsOpen && workspaces.active.root}
        <PanelCatalog mode="sheet" query={ui.catalog.query} />
      {/if}
      {#if ui.helpOpen}
        <HelpSheet />
      {/if}
      {#if ui.onboardingOpen}
        <Onboarding />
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
    overflow: hidden;
  }
  .tabpanel {
    display: grid;
    flex: 1 1 auto;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    min-width: 0;
    min-height: 0;
  }
  .view {
    display: flex;
    grid-area: 1 / 1;
    min-width: 0;
    min-height: 0;
  }
  @media (max-width: 899px) {
    .tabpanel {
      overflow-y: auto;
    }
  }
</style>
