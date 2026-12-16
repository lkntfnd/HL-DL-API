<script lang="ts">
  import { tick } from 'svelte';
  import { dropIndex, NAME_MAX } from '../state/manage';
  import { shortName, type PresetName } from '../state/presets';
  import { workspaces } from '../state/workspaces.svelte';
  import { fit } from '../ui/fit';
  import Icon from '../ui/Icon.svelte';
  import NewWorkspaceMenu from './NewWorkspaceMenu.svelte';

  const DRAG_THRESHOLD = 5;

  let tabRow = $state<HTMLElement>();
  let renaming = $state<string | null>(null);
  let draft = $state('');
  let renameInput = $state<HTMLInputElement>();
  let announcement = $state('');
  let drag = $state<{ id: string; from: number; to: number; active: boolean } | null>(null);
  let dragStartX = 0;
  let suppressClick = false;

  const tabEl = (id: string) => document.getElementById(`tab-${id}`);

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

  async function startRename(id: string) {
    const ws = workspaces.workspaces.find((w) => w.id === id);
    if (!ws) return;
    workspaces.activate(id);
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
    workspaces.rename(id, draft);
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

  function onTabKey(e: KeyboardEvent, index: number) {
    const list = workspaces.workspaces;
    const ws = list[index];
    if (!ws) return;
    if (e.key === 'F2') {
      e.preventDefault();
      void startRename(ws.id);
      return;
    }
    if (e.altKey && e.shiftKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
      e.preventDefault();
      void reorder(ws.id, index + (e.key === 'ArrowRight' ? 1 : -1));
      return;
    }
    let next: number | null = null;
    if (e.key === 'ArrowRight') next = (index + 1) % list.length;
    else if (e.key === 'ArrowLeft') next = (index - 1 + list.length) % list.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = list.length - 1;
    if (next === null) return;
    e.preventDefault();
    const target = list[next];
    if (!target) return;
    workspaces.activate(target.id);
    tabEl(target.id)?.focus();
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

  async function closeTab(e: MouseEvent, id: string) {
    const hadFocus = (e.currentTarget as HTMLElement).matches(':focus');
    const problem = workspaces.closeWorkspace(id);
    if (problem) {
      workspaces.say(problem);
      return;
    }
    if (hadFocus) await focusTab(workspaces.activeId);
  }

  async function create(preset: PresetName | null) {
    const problem = workspaces.create(preset);
    if (problem) {
      workspaces.say(problem);
      return;
    }
    await focusTab(workspaces.activeId);
  }
</script>

<div class="tabbar">
  <div class="tabs" role="tablist" aria-label="Workspaces" bind:this={tabRow} {@attach fit}>
    {#each workspaces.workspaces as ws, i (ws.id)}
      <div
        class="tab"
        role="presentation"
        data-active={ws.id === workspaces.activeId ? '' : undefined}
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
            aria-selected={ws.id === workspaces.activeId}
            aria-controls="workspace"
            aria-label={ws.name}
            aria-keyshortcuts="F2 Alt+Shift+ArrowLeft Alt+Shift+ArrowRight"
            title="{ws.name}. F2 renames. Alt+Shift+Left or Right moves."
            tabindex={ws.id === workspaces.activeId ? 0 : -1}
            onclick={() => {
              if (!suppressClick) workspaces.activate(ws.id);
            }}
            ondblclick={() => void startRename(ws.id)}
            onkeydown={(e) => onTabKey(e, i)}
            onpointerdown={(e) => onPointerDown(e, ws.id, i)}
            onpointermove={onPointerMove}
            onpointerup={onPointerUp}
            onpointercancel={() => (drag = null)}
          >
            <span data-fit="1">{ws.name}</span><span data-fit-alt="1">{shortName(ws.name)}</span>
          </button>
        {/if}
        {#if workspaces.workspaces.length > 1 && renaming !== ws.id}
          <button
            type="button"
            class="close"
            aria-label="Close {ws.name} workspace"
            tabindex={ws.id === workspaces.activeId ? 0 : -1}
            onclick={(e) => void closeTab(e, ws.id)}
          >
            <Icon name="close" />
          </button>
        {/if}
      </div>
    {/each}
  </div>
  <NewWorkspaceMenu onpick={create} />
  <p class="visually-hidden" role="status">{announcement}</p>
</div>

<style>
  .tabbar {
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
  .close {
    display: grid;
    place-items: center;
    width: 24px;
    padding: 0;
    background: transparent;
    border: 0;
    color: inherit;
    opacity: 0;
  }
  .tab:hover .close,
  .tab:focus-within .close {
    opacity: 1;
  }
  .close:hover {
    background: var(--amber-wash);
  }
  .tab[data-active] .close:hover {
    background: var(--on-amber);
    color: var(--amber);
  }
  @media (hover: none) {
    .close {
      opacity: 1;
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
