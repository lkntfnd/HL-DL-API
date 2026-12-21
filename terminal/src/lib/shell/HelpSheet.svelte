<script lang="ts">
  import { onMount } from 'svelte';
  import { KEYWORDS, type Keyword } from '../command/parse';
  import { PANEL_KINDS, panelDef } from '../panels/registry';
  import { workspaces } from '../state/workspaces.svelte';
  import { modal } from './modal';
  import { ui } from './ui.svelte';

  let sheet = $state<HTMLElement>();
  let closeButton = $state<HTMLButtonElement>();

  onMount(() => {
    const opener = document.activeElement;
    closeButton?.focus();
    return () =>
      queueMicrotask(() => {
        const current = document.activeElement;
        if (current !== null && current !== document.body && !sheet?.contains(current)) return;
        if (opener instanceof HTMLElement && opener.isConnected && opener !== document.body) {
          opener.focus();
        } else {
          ui.focusPanel(workspaces.active.focused);
        }
      });
  });

  const keys: [string, string][] = [
    ['Any letter', 'Starts typing in the command line (single-key shortcut)'],
    ['Ctrl K / Cmd K', 'Focus the command line'],
    [
      'Enter',
      'Run the line as typed, or the completion you moved to. LOGOUT and CLOSE WS run only when typed in full',
    ],
    ['Up / Down', 'Move through the completions'],
    ['Tab', 'Accept the completion you moved to; otherwise leave the field'],
    ['Esc', 'Close the completions, then clear the line, then return to the panel'],
    ['Alt + arrows', 'Move focus to the next panel in that direction'],
    ['Arrows on a divider', 'Resize panels; Shift for bigger steps'],
    ['?', 'Show or hide this sheet (single-key shortcut)'],
  ];

  const tabKeys: [string, string][] = [
    ['Left / Right', 'Switch workspace; Home and End jump to the first or last'],
    ['F2', 'Rename the workspace. Enter saves, Esc cancels. Double-click does the same'],
    ['Alt Shift + arrows', 'Move the focused tab left or right. Dragging a tab works too'],
    ['+ button', 'New workspace from a preset, blank, or custom (empty). NEW does the same'],
    ['Add panel button', 'Pick a function to add to the workspace. ADD does the same'],
    ['Settings tab', 'Themes, notifications, keys, workspaces and account. SETTINGS does the same'],
    [
      'Workspace actions (...)',
      'Rename, move left or right, or close the workspace; Undo in the status line lasts 10 seconds. Middle-click on a tab or CLOSE WS also closes',
    ],
    ['EXPORT, IMPORT', 'Save workspaces to a JSON file, or add them from one (up to 256 KiB)'],
  ];

  const alertKeys: [string, string][] = [
    ['Alt + click', 'Set a price alert at the clicked price on a CHART'],
    ['Right-click', 'Same, on the chart plot; Shift + right-click keeps the browser menu'],
    ['A', 'Set a price alert at the keyboard cursor price on a focused CHART'],
    ['BTC ALERT 45000 note', 'Set one from the command line; the server picks above or below'],
    ['Price tab (ALERTS)', 'List, edit, re-arm and delete price alerts'],
  ];

  const rowKeys: [string, string][] = [
    ['Up / Down', 'Move between rows'],
    ['Page Up / Down', 'Move ten rows'],
    ['Home / End', 'First or last row'],
    ['Enter', 'Open the row: the wallet in a WALLET panel, or its coin'],
    ['S', 'Show the row coin in this panel (POS, CHG); seller wallet in WHALES'],
    ['B', 'Buyer wallet in WHALES'],
    ['C', 'Copy the wallet address (POS, CHG)'],
    ['R', 'Refresh the wallet (WALLET)'],
  ];
</script>

<div
  class="sheet"
  role="dialog"
  aria-modal="true"
  aria-labelledby="help-title"
  bind:this={sheet}
  {@attach modal}
>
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
      <label class="check">
        <input
          type="checkbox"
          checked={ui.singleKeys}
          onchange={(e) => ui.setSingleKeys(e.currentTarget.checked)}
        />
        Single-key shortcuts. Off: use Ctrl K for the command line, HELP or the KEYS button for this sheet.
      </label>
      <div class="more">
        <button
          type="button"
          onclick={() => {
            ui.helpOpen = false;
            ui.onboardingOpen = true;
          }}
        >
          First-run guide
        </button>
        <button type="button" onclick={() => ui.openSettings()}>Settings</button>
      </div>
    </section>
    <section aria-labelledby="help-tabs">
      <h3 id="help-tabs">Keys on a workspace tab</h3>
      <dl>
        {#each tabKeys as [key, action] (key)}
          <dt>{key}</dt>
          <dd>{action}</dd>
        {/each}
      </dl>
    </section>
    <section aria-labelledby="help-alerts">
      <h3 id="help-alerts">Price alerts</h3>
      <dl>
        {#each alertKeys as [key, action] (key)}
          <dt>{key}</dt>
          <dd>{action}</dd>
        {/each}
      </dl>
    </section>
    <section aria-labelledby="help-rows">
      <h3 id="help-rows">Keys in a focused table row</h3>
      <dl>
        {#each rowKeys as [key, action] (key)}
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
</div>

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
    grid-template-columns: 19ch 1fr;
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
  .check {
    display: flex;
    align-items: baseline;
    gap: var(--space-4);
    margin-top: var(--space-5);
    color: var(--text);
  }
  .check input {
    margin: 0;
  }
  .more {
    display: flex;
    gap: var(--space-3);
    margin-top: var(--space-4);
  }
  .more button {
    min-height: 24px;
    padding: 0 var(--space-5);
    background: transparent;
    border: 1px solid var(--rule-strong);
    color: var(--text);
  }
  .more button:hover {
    border-color: var(--amber);
    color: var(--amber);
  }
  @media (max-width: 899px) {
    .sheet {
      width: 100%;
      border-left: 0;
    }
  }
</style>
