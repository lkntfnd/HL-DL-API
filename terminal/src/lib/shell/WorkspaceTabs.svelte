<script lang="ts">
  import { tick } from 'svelte';
  import { dropIndex, NAME_MAX, type NewTemplate } from '../state/manage';
  import { PRESET_NAMES, PRESETS, shortNames } from '../state/presets';
  import { workspaces } from '../state/workspaces.svelte';
  import { fit } from '../ui/fit';
  import Icon from '../ui/Icon.svelte';
  import type { MenuItem } from './menu';
  import MenuButton from './MenuButton.svelte';
  import { ui } from './ui.svelte';

  const DRAG_THRESHOLD = 5;

  let tabRow = $state<HTMLElement>();
  let renaming = $state<string | null>(null);
  let draft = $state('');
  let renameInput = $state<HTMLInputElement>();
  let announcement = $state('');
  let drag = $state<{ id: string; from: number; to: number; active: boolean } | null>(null);
  let dragStartX = 0;
  let suppressClick = false;

  const SETTINGS_ID = 'settings';
  const NEW_ITEMS: MenuItem<NewTemplate>[] = [
    ...PRESET_NAMES.map((p) => ({ id: p, label: PRESETS[p].name, detail: 'preset' })),
    { id: 'blank', label: 'Blank', detail: 'one quote monitor' },
    { id: 'custom', label: 'Custom', detail: 'empty, pick panels' },
  ];
  type Action = 'rename' | 'left' | 'right' | 'close';

  const codes = $derived(shortNames(workspaces.workspaces.map((w) => w.name)));
  /** The tab kept longest when space runs out; frozen while the pointer is on the strip so a click does not move the tabs. */
  let pointerOver = $state(false);
  let fitFor = $state(workspaces.activeId);
  $effect(() => {
    if (!pointerOver) fitFor = workspaces.activeId;
  });
  /** Fit step per tab: inactive tabs from the right shorten first, the kept tab last. */
  const fitSteps = $derived.by(() => {
    const ids = workspaces.workspaces.map((w) => w.id);
    const order = [...ids.filter((id) => id !== fitFor).reverse(), fitFor];
    return new Map(order.map((id, i) => [id, i + 1]));
  });
  const hover = (e: PointerEvent, over: boolean) => {
    if (e.pointerType !== 'touch') pointerOver = over;
  };
  const reducedMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const activeIndex = $derived(
    workspaces.workspaces.findIndex((w) => w.id === workspaces.activeId),
  );
  const actionItems = $derived<MenuItem<Action>[]>([
    { id: 'rename', label: 'Rename', detail: 'F2', disabled: ui.settingsOpen },
    {
      id: 'left',
      label: 'Move left',
      detail: 'Alt+Shift+Left',
      disabled: ui.settingsOpen || activeIndex <= 0,
    },
    {
      id: 'right',
      label: 'Move right',
      detail: 'Alt+Shift+Right',
      disabled: ui.settingsOpen || activeIndex >= workspaces.workspaces.length - 1,
    },
    {
      id: 'close',
      label: 'Close',
      detail: 'CLOSE WS',
      disabled: ui.settingsOpen || workspaces.workspaces.length <= 1,
    },
  ]);
  let scrollable = $state({ left: false, right: false });
  const tabEl = (id: string) => document.getElementById(`tab-${id}`);
  const selected = (id: string) => !ui.settingsOpen && id === workspaces.activeId;

  function show(id: string) {
    if (id === SETTINGS_ID) {
      ui.openSettings();
      return;
    }
    ui.closeSettings();
    workspaces.activate(id);
  }

  async function focusTab(id: string) {
    await tick();
    tabEl(id)?.focus();
  }

  $effect(() => {
    const id = workspaces.activeId;
    const row = tabRow;
    if (!row) return;
    requestAnimationFrame(() =>
      row
        .querySelector(`#tab-${CSS.escape(id)}`)
        ?.scrollIntoView({ block: 'nearest', inline: 'nearest' }),
    );
  });

  function measure() {
    const row = tabRow;
    if (!row) return;
    const left = row.scrollLeft > 1;
    const right = row.scrollLeft + row.clientWidth < row.scrollWidth - 1;
    if (left !== scrollable.left || right !== scrollable.right) scrollable = { left, right };
  }

  $effect(() => {
    const row = tabRow;
    if (!row) return;
    const sizes = new ResizeObserver(measure);
    sizes.observe(row);
    for (const child of row.children) sizes.observe(child);
    measure();
    return () => sizes.disconnect();
  });

  function scrollTabs(direction: 1 | -1) {
    tabRow?.scrollBy({
      left: direction * tabRow.clientWidth * 0.8,
      behavior: reducedMotion() ? 'instant' : 'smooth',
    });
  }

  async function startRename(id: string) {
    const ws = workspaces.workspaces.find((w) => w.id === id);
    if (!ws) return;
    show(id);
    draft = ws.name;
    renaming = id;
    await tick();
    renameInput?.focus();
    renameInput?.select();
  }

  async function finishRename(id: string, save: boolean) {
    if (renaming !== id) return;
    if (save) {
      const problem = workspaces.rename(id, draft);
      if (problem) {
        workspaces.say(problem);
        renameInput?.focus();
        return;
      }
    }
    renaming = null;
    await focusTab(id);
  }

  function onRenameKey(e: KeyboardEvent, id: string) {
    if (e.key === 'Enter') {
      e.preventDefault();
      void finishRename(id, true);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      void finishRename(id, false);
    }
  }

  function onRenameBlur(id: string) {
    if (renaming !== id) return;
    const problem = workspaces.rename(id, draft);
    if (problem) workspaces.say(`${problem} The name was not changed.`);
    renaming = null;
  }

  async function reorder(id: string, to: number) {
    const list = workspaces.workspaces;
    const from = list.findIndex((w) => w.id === id);
    const name = list[from]?.name;
    if (name === undefined) return;
    const index = workspaces.move(id, to);
    announcement =
      index === from
        ? `${name} is already ${to < from ? 'first' : 'last'}.`
        : `${name} moved to position ${index + 1} of ${list.length}.`;
    await focusTab(id);
  }

  /** Arrow keys move across the workspace tabs and the Settings tab after them. */
  function onTabKey(e: KeyboardEvent, index: number) {
    const ids = [...workspaces.workspaces.map((w) => w.id), SETTINGS_ID];
    const id = ids[index];
    if (id === undefined) return;
    if (id !== SETTINGS_ID && e.key === 'F2') {
      e.preventDefault();
      void startRename(id);
      return;
    }
    if (
      id !== SETTINGS_ID &&
      e.altKey &&
      e.shiftKey &&
      (e.key === 'ArrowLeft' || e.key === 'ArrowRight')
    ) {
      e.preventDefault();
      void reorder(id, index + (e.key === 'ArrowRight' ? 1 : -1));
      return;
    }
    let next: number | null = null;
    if (e.key === 'ArrowRight') next = (index + 1) % ids.length;
    else if (e.key === 'ArrowLeft') next = (index - 1 + ids.length) % ids.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = ids.length - 1;
    if (next === null) return;
    e.preventDefault();
    const target = ids[next];
    if (target === undefined) return;
    show(target);
    tabEl(target)?.focus();
  }

  function onPointerDown(e: PointerEvent, id: string, index: number) {
    if (e.button !== 0 || e.pointerType === 'touch') return;
    dragStartX = e.clientX;
    drag = { id, from: index, to: index, active: false };
  }

  function onPointerMove(e: PointerEvent) {
    if (!drag || !tabRow) return;
    if (!drag.active) {
      if (Math.abs(e.clientX - dragStartX) < DRAG_THRESHOLD) return;
      drag.active = true;
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    }
    const mids = [...tabRow.querySelectorAll('.tab')].map((el) => {
      const r = el.getBoundingClientRect();
      return r.left + r.width / 2;
    });
    drag.to = dropIndex(mids, drag.from, e.clientX);
  }

  function onPointerUp() {
    const d = drag;
    drag = null;
    if (!d?.active) return;
    suppressClick = true;
    setTimeout(() => (suppressClick = false), 0);
    if (d.to !== d.from) void reorder(d.id, d.to);
  }

  function dropSide(index: number): 'before' | 'after' | undefined {
    if (!drag?.active || drag.to === drag.from || drag.to !== index) return undefined;
    return drag.to > drag.from ? 'after' : 'before';
  }

  async function closeTab(id: string, refocus: boolean) {
    const problem = workspaces.closeWorkspace(id);
    if (problem) {
      workspaces.say(problem);
      return;
    }
    if (refocus) await focusTab(workspaces.activeId);
  }

  function act(action: Action) {
    const id = workspaces.activeId;
    if (action === 'rename') void startRename(id);
    else if (action === 'left') void reorder(id, activeIndex - 1);
    else if (action === 'right') void reorder(id, activeIndex + 1);
    else void closeTab(id, true);
  }

  async function create(template: NewTemplate) {
    const problem = workspaces.create(template);
    if (problem) {
      workspaces.say(problem);
      return;
    }
    ui.closeSettings();
    if (template !== 'custom') {
      await focusTab(workspaces.activeId);
      return;
    }
    await tick();
    ui.focusPanel(null);
  }

  function openCatalog() {
    ui.closeSettings();
    ui.catalog = { query: '' };
  }
</script>

<div class="tabbar">
  <div class="tablist" role="tablist" aria-label="Workspaces and settings">
    <div
      class="tabs"
      role="presentation"
      bind:this={tabRow}
      onscroll={measure}
      onpointerenter={(e) => hover(e, true)}
      onpointerleave={(e) => hover(e, false)}
      {@attach fit}
    >
      {#each workspaces.workspaces as ws, i (ws.id)}
        <div
          class="tab"
          role="presentation"
          data-active={selected(ws.id) ? '' : undefined}
          data-dragging={drag?.active && drag.id === ws.id ? '' : undefined}
          data-drop={dropSide(i)}
        >
          {#if renaming === ws.id}
            <input
              class="rename"
              type="text"
              aria-label="Workspace name"
              maxlength={NAME_MAX}
              size={Math.max(8, draft.length + 1)}
              autocomplete="off"
              spellcheck="false"
              bind:this={renameInput}
              bind:value={draft}
              onkeydown={(e) => onRenameKey(e, ws.id)}
              onblur={() => onRenameBlur(ws.id)}
            />
          {:else}
            <button
              type="button"
              role="tab"
              id="tab-{ws.id}"
              aria-selected={selected(ws.id)}
              aria-controls="workspace"
              aria-label="{ws.name}, {codes[i]}"
              aria-keyshortcuts="F2 Alt+Shift+ArrowLeft Alt+Shift+ArrowRight"
              title="{ws.name}. F2 renames. Alt+Shift+Left or Right moves. Middle-click closes."
              tabindex={selected(ws.id) ? 0 : -1}
              onclick={() => {
                if (!suppressClick) show(ws.id);
              }}
              onauxclick={(e) => {
                if (e.button === 1 && workspaces.workspaces.length > 1) {
                  e.preventDefault();
                  void closeTab(ws.id, false);
                }
              }}
              ondblclick={() => void startRename(ws.id)}
              onkeydown={(e) => onTabKey(e, i)}
              onpointerdown={(e) => onPointerDown(e, ws.id, i)}
              onpointermove={onPointerMove}
              onpointerup={onPointerUp}
              onpointercancel={() => (drag = null)}
            >
              <span data-fit={fitSteps.get(ws.id)}>{ws.name}</span><span
                data-fit-alt={fitSteps.get(ws.id)}
              >
                {codes[i]}
              </span>
            </button>
          {/if}
        </div>
      {/each}
    </div>
    <button
      type="button"
      role="tab"
      id="tab-{SETTINGS_ID}"
      class="settings-tab"
      aria-selected={ui.settingsOpen}
      aria-controls="workspace"
      aria-label="Settings"
      title="Settings: themes, notifications, keys"
      tabindex={ui.settingsOpen ? 0 : -1}
      data-active={ui.settingsOpen ? '' : undefined}
      onclick={() => show(SETTINGS_ID)}
      onkeydown={(e) => onTabKey(e, workspaces.workspaces.length)}
    >
      <Icon name="settings" />
    </button>
  </div>
  {#if scrollable.left || scrollable.right}
    <span class="scroll">
      <button
        type="button"
        tabindex="-1"
        aria-label="Scroll tabs left"
        title="Scroll tabs left"
        disabled={!scrollable.left}
        onclick={() => scrollTabs(-1)}
      >
        &lsaquo;
      </button><button
        type="button"
        tabindex="-1"
        aria-label="Scroll tabs right"
        title="Scroll tabs right"
        disabled={!scrollable.right}
        onclick={() => scrollTabs(1)}
      >
        &rsaquo;
      </button>
    </span>
  {/if}
  <MenuButton label="Actions for {workspaces.active.name}" items={actionItems} onpick={act}>
    <svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true" focusable="false">
      <path d="M1.5 5h2v2h-2zM5 5h2v2H5zM8.5 5h2v2h-2z" fill="currentColor" />
    </svg>
  </MenuButton>
  <MenuButton label="New workspace" items={NEW_ITEMS} onpick={create}>
    <Icon name="plus" />
  </MenuButton>
  <button
    type="button"
    class="tool"
    aria-label="Add panel"
    title="Add panel to this workspace (ADD)"
    aria-haspopup="dialog"
    aria-expanded={ui.catalog !== null}
    onclick={openCatalog}
  >
    <Icon name="split-right" />
  </button>
  <p class="visually-hidden" role="status">{announcement}</p>
</div>

<style>
  .tabbar {
    display: flex;
    align-items: stretch;
    gap: var(--space-1);
    min-width: 0;
  }
  .tablist {
    display: flex;
    align-items: stretch;
    gap: var(--space-1);
    min-width: 0;
  }
  .tabs {
    display: flex;
    align-items: stretch;
    gap: var(--space-1);
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .tab {
    position: relative;
    display: flex;
    flex: 0 0 auto;
    align-items: stretch;
    border: 1px solid var(--rule);
    color: var(--text-2);
    user-select: none;
  }
  .tab:hover {
    color: var(--amber);
    border-color: var(--amber-dim);
  }
  .tab[data-active] {
    background: var(--amber);
    border-color: var(--amber);
    color: var(--on-amber);
  }
  .tab[data-dragging] {
    opacity: 0.6;
  }
  .tab[data-drop]::before {
    content: '';
    position: absolute;
    top: 0;
    bottom: 0;
    width: 3px;
    background: var(--text);
  }
  .tab[data-drop='before']::before {
    left: 0;
  }
  .tab[data-drop='after']::before {
    right: 0;
  }
  [role='tab'] {
    padding: 0 var(--space-4);
    background: transparent;
    border: 0;
    color: inherit;
  }
  .tab[data-active] [role='tab'] {
    font-weight: 700;
  }
  .tab[data-active] :focus-visible {
    outline-color: var(--on-amber);
  }
  :focus-visible {
    outline-offset: -2px;
  }
  .settings-tab,
  .tool {
    display: grid;
    flex: 0 0 auto;
    place-items: center;
    min-width: 24px;
    min-height: 24px;
    padding: 0 var(--space-2);
    background: transparent;
    border: 1px solid var(--rule);
    color: var(--text-2);
  }
  .settings-tab:hover,
  .tool:hover,
  .tool[aria-expanded='true'] {
    color: var(--amber);
    border-color: var(--amber-dim);
  }
  .settings-tab[data-active] {
    background: var(--amber);
    border-color: var(--amber);
    color: var(--on-amber);
  }
  .settings-tab[data-active]:focus-visible {
    outline-color: var(--on-amber);
  }
  .scroll {
    display: flex;
    flex: 0 0 auto;
  }
  .scroll button {
    min-width: 24px;
    min-height: 24px;
    padding: 0;
    background: transparent;
    border: 1px solid var(--rule);
    color: var(--amber);
    font-weight: 700;
  }
  .scroll button:disabled {
    color: var(--text-3);
  }
  @media (forced-colors: active) {
    .tab[data-active],
    .settings-tab[data-active] {
      border: 2px solid Highlight;
    }
  }
  .rename {
    min-width: 0;
    padding: 0 var(--space-4);
    background: var(--ground);
    border: 0;
    color: var(--text);
    font-weight: 700;
  }
  .rename:focus-visible {
    outline: 2px solid var(--amber);
    outline-offset: -2px;
  }
</style>
