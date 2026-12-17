<script lang="ts">
  import { onMount, tick } from 'svelte';
  import ThemeGallery from '../settings/ThemeGallery.svelte';
  import { modal } from '../shell/modal';
  import { ui, type SettingsSection } from '../shell/ui.svelte';
  import { writePrefs } from '../state/prefs';
  import { workspaces } from '../state/workspaces.svelte';

  const QUICK_THEMES = ['amber', 'paper', 'mono', 'okabe'] as const;
  const KEYS: [string, string][] = [
    ['BTC LIQ, Enter', 'Type a coin and a function to open it in the focused panel'],
    ['Ctrl K / Cmd K', 'Jump to the command line from anywhere'],
    ['Alt + arrows', 'Move between panels'],
    ['Left / Right on a tab', 'Switch workspace; + adds one'],
    ['?', 'Every key and function'],
  ];

  let heading = $state<HTMLElement>();
  let opener: Element | null = null;

  onMount(() => {
    opener = document.activeElement;
    heading?.focus();
  });

  async function finish(section: SettingsSection | null = null) {
    writePrefs({ onboarded: true });
    ui.onboardingOpen = false;
    if (section) {
      ui.openSettings(section);
      return;
    }
    await tick();
    if (opener instanceof HTMLElement && opener !== document.body && opener.isConnected)
      opener.focus();
    else ui.focusPanel(workspaces.active.focused);
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    void finish();
  }
</script>

<div
  class="sheet"
  role="dialog"
  aria-modal="true"
  aria-labelledby="onboarding-title"
  tabindex="-1"
  {onkeydown}
  {@attach modal}
>
  <header>
    <h2 id="onboarding-title" tabindex="-1" bind:this={heading}>Set up the terminal</h2>
    <button type="button" onclick={() => void finish()}>Skip</button>
  </header>
  <div class="content">
    <section aria-labelledby="onboarding-theme">
      <h3 id="onboarding-theme">Pick a look</h3>
      <ThemeGallery labelledby="onboarding-theme" only={QUICK_THEMES} compact />
      <button type="button" class="link" onclick={() => void finish('appearance')}>
        Six more themes in Settings
      </button>
    </section>
    <section aria-labelledby="onboarding-alerts">
      <h3 id="onboarding-alerts">Alerts on your phone (optional)</h3>
      <p>
        The server can send liquidations, whale trades and funding moves to Telegram or Discord,
        even when this tab is closed.
      </p>
      <div class="row">
        <button type="button" class="btn" onclick={() => void finish('notifications')}>
          Connect Telegram
        </button>
        <button type="button" class="btn" onclick={() => void finish('notifications')}>
          Connect Discord
        </button>
      </div>
    </section>
    <section aria-labelledby="onboarding-keys">
      <h3 id="onboarding-keys">Five keys</h3>
      <dl>
        {#each KEYS as [key, action] (key)}
          <dt>{key}</dt>
          <dd>{action}</dd>
        {/each}
      </dl>
    </section>
  </div>
  <footer>
    <p>This guide stays in Help (press ? or type HELP).</p>
    <button type="button" class="btn primary" onclick={() => void finish()}>Done</button>
  </footer>
</div>

<style>
  .sheet {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: var(--z-sheet);
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    width: min(100%, 38rem);
    background: var(--panel-raised);
    border-left: 1px solid var(--amber);
  }
  .sheet:focus {
    outline: none;
  }
  header {
    display: flex;
    align-items: stretch;
    justify-content: space-between;
    min-height: 24px;
    background: var(--amber);
    color: var(--on-amber);
    font-weight: 700;
  }
  h2 {
    display: flex;
    align-items: center;
    padding-left: var(--space-4);
  }
  h2:focus {
    outline: none;
  }
  header button {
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
    padding: var(--space-5) var(--space-6) var(--space-6);
  }
  section + section {
    margin-top: var(--space-7);
  }
  h3 {
    margin-bottom: var(--space-4);
    color: var(--amber);
    font-weight: 700;
  }
  p {
    max-width: 62ch;
    color: var(--text-2);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    margin-top: var(--space-4);
  }
  .btn {
    min-height: 24px;
    padding: 0 var(--space-5);
    background: transparent;
    border: 1px solid var(--rule-strong);
    color: var(--text);
    font-weight: 700;
  }
  .btn:hover {
    border-color: var(--amber);
    color: var(--amber);
  }
  .btn.primary {
    background: var(--amber);
    border-color: var(--amber);
    color: var(--on-amber);
  }
  .btn.primary:hover {
    background: var(--amber-hover);
    color: var(--on-amber);
  }
  .btn.primary:focus-visible {
    outline-color: var(--text);
    outline-offset: 1px;
  }
  .link {
    margin-top: var(--space-2);
    padding: 0;
    min-height: 24px;
    background: transparent;
    border: 0;
    color: var(--amber);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  dl {
    display: grid;
    grid-template-columns: 22ch 1fr;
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
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-5);
    padding: var(--space-4) var(--space-6);
    border-top: 1px solid var(--rule);
  }
  footer p {
    font-size: var(--fs-2);
  }
  @media (pointer: coarse) {
    .btn,
    .link,
    header button {
      min-height: 44px;
    }
  }
  @media (max-width: 899px) {
    .sheet {
      width: 100%;
      border-left: 0;
    }
    dl {
      grid-template-columns: 1fr;
    }
  }
</style>
