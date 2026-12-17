<script lang="ts">
  import { tick } from 'svelte';
  import { ui, type SettingsSection } from '../shell/ui.svelte';
  import { auth } from '../state/auth.svelte';
  import { exportWorkspaces, pickWorkspaceFile } from '../state/transfer';
  import { PRESET_NAMES, PRESETS } from '../state/presets';
  import { workspaces } from '../state/workspaces.svelte';
  import NotificationSettings from './NotificationSettings.svelte';
  import ThemeGallery from './ThemeGallery.svelte';
  import './settings.css';

  const SECTIONS: { id: SettingsSection; label: string }[] = [
    { id: 'appearance', label: 'Appearance' },
    { id: 'notifications', label: 'Notifications' },
    { id: 'keyboard', label: 'Keyboard' },
    { id: 'workspaces', label: 'Workspaces' },
    { id: 'account', label: 'Account' },
  ];

  const presetNames = PRESET_NAMES.map((p) => PRESETS[p].name).join(', ');
  let content = $state<HTMLElement>();
  let current = $state<SettingsSection>('appearance');
  let confirmReset = $state(false);
  let workspaceNote = $state('');
  let jumping = false;
  const SPY_SLACK_PX = 24;

  const sectionId = (id: SettingsSection) => `settings-${id}`;

  async function go(id: SettingsSection, focus = true) {
    await tick();
    const section = document.getElementById(sectionId(id));
    // Scroll only this pane; scrollIntoView would also scroll the clipped workspace around it.
    if (content && section) {
      const before = content.scrollTop;
      content.scrollTop = Math.max(0, section.offsetTop - 12);
      jumping = content.scrollTop !== before;
    }
    if (focus) document.getElementById(`${sectionId(id)}-title`)?.focus({ preventScroll: true });
    current = id;
  }

  $effect(() => {
    const target = ui.settingsTarget;
    if (target === null) return;
    ui.settingsTarget = null;
    void go(target);
  });

  /** The section at the top of the pane, or the last one once the pane is scrolled to the end. */
  function onscroll() {
    const root = content;
    if (!root) return;
    if (jumping) {
      jumping = false;
      return;
    }
    if (root.scrollTop + root.clientHeight >= root.scrollHeight - 2) {
      current = SECTIONS.at(-1)!.id;
      return;
    }
    const line = root.scrollTop + SPY_SLACK_PX;
    let at: SettingsSection = SECTIONS[0]!.id;
    for (const s of SECTIONS) {
      const el = document.getElementById(sectionId(s.id));
      if (el && el.offsetTop - 12 <= line) at = s.id;
    }
    current = at;
  }

  async function back() {
    ui.closeSettings();
    await tick();
    document.getElementById(`tab-${workspaces.activeId}`)?.focus();
  }

  function exportAll(all: boolean) {
    workspaceNote = `Downloaded ${exportWorkspaces(all)}.`;
  }

  function reset() {
    if (!confirmReset) {
      confirmReset = true;
      return;
    }
    confirmReset = false;
    workspaces.resetToPresets();
    workspaceNote = `Workspaces reset to the presets: ${presetNames}.`;
  }
</script>

<div class="settings">
  <header class="bar">
    <h2>SETTINGS</h2>
    <button type="button" onclick={back}>Back to workspace</button>
  </header>
  <div class="layout">
    <nav aria-label="Settings sections">
      <ul>
        {#each SECTIONS as s (s.id)}
          <li>
            <a
              href="#{sectionId(s.id)}"
              aria-current={current === s.id ? 'true' : undefined}
              onclick={(e) => {
                e.preventDefault();
                void go(s.id);
              }}
            >
              {s.label}
            </a>
          </li>
        {/each}
      </ul>
    </nav>
    <div class="content" bind:this={content} {onscroll}>
      <section id={sectionId('appearance')} aria-labelledby="settings-appearance-title">
        <h3 id="settings-appearance-title" tabindex="-1">Appearance</h3>
        <p class="settings-help">
          Every theme keeps the same layout and meets WCAG AA contrast for text. Charts redraw in
          the new colours at once. The choice is saved in this browser.
        </p>
        <ThemeGallery labelledby="settings-appearance-title" />
      </section>

      <section id={sectionId('notifications')} aria-labelledby="settings-notifications-title">
        <h3 id="settings-notifications-title" tabindex="-1">Notifications</h3>
        <p class="settings-help">
          The server sends alerts to Telegram or Discord even when this terminal is closed. Tokens
          and webhook URLs go to the server once and are never shown again.
        </p>
        <NotificationSettings />
      </section>

      <section id={sectionId('keyboard')} aria-labelledby="settings-keyboard-title">
        <h3 id="settings-keyboard-title" tabindex="-1">Keyboard</h3>
        <label class="settings-check">
          <input
            type="checkbox"
            checked={ui.singleKeys}
            onchange={(e) => ui.setSingleKeys(e.currentTarget.checked)}
          />
          Single-key shortcuts: any letter starts the command line and ? opens the key list.
        </label>
        <p class="settings-help">
          Turn this off if a screen reader or another tool uses single keys. Ctrl K (Cmd K on a Mac)
          still opens the command line, and HELP lists every key.
        </p>
        <div class="settings-actions">
          <button type="button" class="settings-btn" onclick={() => (ui.helpOpen = true)}>
            Show all keys
          </button>
          <button type="button" class="settings-btn" onclick={() => (ui.onboardingOpen = true)}>
            Show the first-run guide
          </button>
        </div>
      </section>

      <section id={sectionId('workspaces')} aria-labelledby="settings-workspaces-title">
        <h3 id="settings-workspaces-title" tabindex="-1">Workspaces</h3>
        <p class="settings-help">
          Workspaces live in this browser. Export them to a JSON file to keep a copy or move them to
          another browser; importing adds them next to the ones you have.
        </p>
        <div class="settings-actions">
          <button type="button" class="settings-btn" onclick={() => exportAll(false)}>
            Export {workspaces.active.name}
          </button>
          <button type="button" class="settings-btn" onclick={() => exportAll(true)}>
            Export all
          </button>
          <button type="button" class="settings-btn" onclick={pickWorkspaceFile}>
            Import file
          </button>
          <button
            type="button"
            class="settings-btn"
            onclick={reset}
            onblur={() => (confirmReset = false)}
          >
            {confirmReset ? 'Confirm: replace all with presets' : 'Reset to presets'}
          </button>
        </div>
        <p class="settings-help" role="status">
          {confirmReset
            ? `Reset replaces all ${workspaces.workspaces.length} workspaces with the presets: ${presetNames}. Press again to confirm; moving away cancels. Export first to keep them.`
            : workspaceNote}
        </p>
      </section>

      <section id={sectionId('account')} aria-labelledby="settings-account-title">
        <h3 id="settings-account-title" tabindex="-1">Account</h3>
        <p class="settings-state">
          {#if auth.state.phase === 'signed-in'}
            Signed in. The API key is kept
            {auth.state.remembered
              ? 'on this device (local storage) until you sign out.'
              : 'for this browser tab only (session storage).'}
          {:else}
            Signed out.
          {/if}
        </p>
        <div class="settings-actions">
          <button type="button" class="settings-btn" onclick={() => (ui.keyPrompt = true)}>
            Change key
          </button>
          <button
            type="button"
            class="settings-btn"
            onclick={() => {
              ui.closeSettings();
              auth.signOut('Signed out. The key was removed from this browser.');
            }}
          >
            Sign out
          </button>
        </div>
      </section>
    </div>
  </div>
</div>

<style>
  .settings {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    flex: 1 1 auto;
    min-width: 0;
    min-height: 0;
    background: var(--panel);
    border: 1px solid var(--amber-dim);
  }
  .bar {
    display: flex;
    align-items: stretch;
    justify-content: space-between;
    min-height: 24px;
    background: var(--amber);
    color: var(--on-amber);
  }
  .bar h2 {
    display: flex;
    align-items: center;
    padding: 0 var(--space-4);
    font-weight: 700;
  }
  .bar button {
    padding: 0 var(--space-5);
    background: transparent;
    border: 0;
    color: var(--on-amber);
    font-weight: 700;
  }
  .bar button:hover {
    background: var(--on-amber);
    color: var(--amber);
  }
  .bar button:focus-visible {
    outline-color: var(--on-amber);
  }
  .layout {
    display: grid;
    grid-template-columns: 13rem minmax(0, 1fr);
    min-height: 0;
  }
  nav {
    padding: var(--space-5) 0;
    border-right: 1px solid var(--rule);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  nav a {
    display: block;
    padding: var(--space-2) var(--space-5);
    color: var(--text-2);
    text-decoration: none;
    line-height: var(--row-h);
  }
  nav a:hover {
    color: var(--amber);
  }
  nav a[aria-current] {
    background: var(--amber-wash);
    color: var(--amber);
    font-weight: 700;
  }
  .content {
    position: relative;
    overflow: auto;
    padding: var(--space-5) var(--space-7) var(--space-7);
    scroll-padding-top: var(--space-5);
  }
  section + section {
    margin-top: var(--space-7);
    padding-top: var(--space-7);
    border-top: 1px solid var(--rule);
  }
  section > :global(* + *) {
    margin-top: var(--space-5);
  }
  h3 {
    color: var(--amber);
    font-size: var(--fs-4);
    font-weight: 700;
  }
  h3:focus {
    outline: none;
  }
  @media (forced-colors: active) {
    nav a[aria-current] {
      outline: 2px solid Highlight;
      outline-offset: -2px;
    }
  }
  @media (pointer: coarse) {
    .bar,
    .bar button {
      min-height: 44px;
    }
    nav a {
      display: flex;
      align-items: center;
      min-height: 44px;
    }
  }
  @media (max-width: 899px) {
    .layout {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: auto minmax(0, 1fr);
    }
    nav {
      padding: 0;
      border-right: 0;
      border-bottom: 1px solid var(--rule);
      overflow-x: auto;
    }
    ul {
      display: flex;
      flex-wrap: wrap;
    }
    nav a {
      white-space: nowrap;
    }
    .content {
      padding: var(--space-5) var(--space-4) var(--space-7);
    }
  }
</style>
