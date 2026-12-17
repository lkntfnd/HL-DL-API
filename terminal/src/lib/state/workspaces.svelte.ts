import type { SettingValue } from '../panels/define';
import type { PanelKind } from '../panels/registry';
import type { Direction, SplitDir } from './layout';
import type { LinkColor } from './links';
import {
  addImported,
  buildExport,
  createWorkspace,
  MAX_WORKSPACES,
  moveWorkspace,
  parseImport,
  removeWorkspace,
  renameWorkspace,
  restoreWorkspace,
  type NewTemplate,
  type Removed,
} from './manage';
import { defaultWorkspaces, findPreset } from './presets';
import {
  addPanel,
  closePanel,
  focusPanel,
  moveFocus,
  parsePersisted,
  resizeSplit,
  setKind,
  setLink,
  setSymbol,
  splitPanel,
  STORAGE_VERSION,
  updateSettings,
  type Persisted,
  type Workspace,
} from './workspace';

const STORAGE_KEY = 'hldl.workspaces';
const SAVE_DELAY_MS = 300;
const UNDO_MS = 10_000;
const NOTICE_MS = 15_000;

class WorkspaceStore {
  workspaces = $state.raw<Workspace[]>(defaultWorkspaces());
  activeId = $state('overview');
  notice = $state<string | null>(null);
  undoable = $state(false);
  #closed: Removed | null = null;
  #noticeTimer: ReturnType<typeof setTimeout> | null = null;
  #saveTimer: ReturnType<typeof setTimeout> | null = null;

  get active(): Workspace {
    return this.workspaces.find((w) => w.id === this.activeId) ?? this.workspaces[0]!;
  }

  load(): void {
    let raw: string | null = null;
    try {
      raw = window.localStorage.getItem(STORAGE_KEY);
    } catch {
      this.say('This browser blocks local storage; workspace changes last until the tab closes.');
      return;
    }
    if (raw === null) return;
    let parsed: Persisted | null = null;
    try {
      parsed = parsePersisted(JSON.parse(raw));
    } catch {
      parsed = null;
    }
    if (!parsed) {
      this.say('Saved workspaces could not be read, so the presets were loaded.');
      return;
    }
    this.workspaces = parsed.workspaces;
    this.activeId = parsed.activeId;
  }

  #save(): void {
    if (this.#saveTimer !== null) clearTimeout(this.#saveTimer);
    this.#saveTimer = setTimeout(() => {
      this.#saveTimer = null;
      const data: Persisted = {
        version: STORAGE_VERSION,
        activeId: this.activeId,
        workspaces: this.workspaces,
      };
      try {
        window.localStorage.setItem(STORAGE_KEY, JSON.stringify(data));
      } catch {
        this.say('Workspaces could not be saved: local storage is full or blocked.');
      }
    }, SAVE_DELAY_MS);
  }

  #update(change: (ws: Workspace) => Workspace): void {
    const current = this.active;
    const next = change(current);
    if (next === current) return;
    this.workspaces = this.workspaces.map((w) => (w.id === current.id ? next : w));
    this.#save();
  }

  focus(panelId: string): void {
    this.#update((ws) => focusPanel(ws, panelId));
  }

  moveFocus(direction: Direction): void {
    this.#update((ws) => moveFocus(ws, direction));
  }

  split(dir: SplitDir, panelId = this.active.focused): void {
    if (panelId !== null) this.#update((ws) => splitPanel(ws, panelId, dir));
  }

  /** Closing the last panel leaves an empty workspace that shows the panel catalog. */
  close(panelId = this.active.focused): boolean {
    const before = this.active;
    if (panelId !== null) this.#update((ws) => closePanel(ws, panelId));
    return this.active !== before;
  }

  addPanel(kind: PanelKind, dir: SplitDir): void {
    this.#update((ws) => addPanel(ws, kind, dir));
  }

  /** Switches the focused panel to `kind`; in an empty workspace it adds the panel instead. */
  setKind(kind: PanelKind, panelId = this.active.focused): void {
    if (panelId === null) this.addPanel(kind, 'row');
    else this.#update((ws) => setKind(ws, panelId, kind));
  }

  setSymbol(symbol: string | null, panelId = this.active.focused): void {
    if (panelId !== null) this.#update((ws) => setSymbol(ws, panelId, symbol));
  }

  setLink(link: LinkColor | null, panelId = this.active.focused): void {
    if (panelId !== null) this.#update((ws) => setLink(ws, panelId, link));
  }

  updateSettings(panelId: string, patch: Readonly<Record<string, SettingValue>>): void {
    this.#update((ws) => updateSettings(ws, panelId, patch));
  }

  resize(path: readonly number[], index: number, delta: number): void {
    this.#update((ws) => resizeSplit(ws, path, index, delta));
  }

  activate(id: string): void {
    if (this.activeId === id || !this.workspaces.some((w) => w.id === id)) return;
    this.activeId = id;
    this.#save();
  }

  openLayout(name: string): string | null {
    const lower = name.trim().toLowerCase();
    const existing = this.workspaces.find((w) => w.name.toLowerCase() === lower);
    if (existing) {
      this.activate(existing.id);
      return null;
    }
    const preset = findPreset(lower);
    if (!preset) {
      const names = this.workspaces.map((w) => w.name).join(', ');
      return `No workspace named ${name}. Open one of: ${names}.`;
    }
    return this.create(preset);
  }

  create(template: NewTemplate): string | null {
    const made = createWorkspace(this.workspaces, template, Date.now());
    if (!made.ok) return made.error;
    this.workspaces = made.workspaces;
    this.activate(made.workspace.id);
    this.#save();
    return null;
  }

  /** Replaces every workspace with the presets. */
  resetToPresets(): void {
    this.dismissNotice();
    this.workspaces = defaultWorkspaces();
    this.activeId = this.workspaces[0]!.id;
    this.#save();
  }

  rename(id: string, raw: string): string | null {
    const renamed = renameWorkspace(this.workspaces, id, raw);
    if (!renamed.ok) return renamed.error;
    this.workspaces = renamed.workspaces;
    this.#save();
    return null;
  }

  closeWorkspace(id = this.activeId): string | null {
    const removed = removeWorkspace(this.workspaces, this.activeId, id);
    if (!removed.ok) return removed.error;
    this.workspaces = removed.workspaces;
    this.activeId = removed.activeId;
    this.#show(
      `Closed workspace ${removed.removed.workspace.name}. UNDO within 10 seconds.`,
      removed.removed,
    );
    this.#save();
    return null;
  }

  /** Returns the id of the restored workspace, or null when there is nothing to restore. */
  undoClose(): string | null {
    const closed = this.#closed;
    if (!closed) return null;
    const restored = restoreWorkspace(this.workspaces, this.activeId, closed, Date.now());
    if (!restored.ok) {
      this.say(restored.error);
      return null;
    }
    const before = new Set(this.workspaces.map((w) => w.id));
    this.workspaces = restored.workspaces;
    this.activeId = restored.activeId;
    this.say(`Restored workspace ${closed.workspace.name}.`);
    this.#save();
    return restored.workspaces.find((w) => !before.has(w.id))?.id ?? null;
  }

  /** Holds the notice (and its undo window) while the pointer or focus is on it. */
  pauseNotice(): void {
    if (this.#noticeTimer !== null) clearTimeout(this.#noticeTimer);
    this.#noticeTimer = null;
  }

  resumeNotice(): void {
    if (this.notice !== null) this.#arm();
  }

  #show(message: string, closed: Removed | null = null): void {
    this.#closed = closed;
    this.undoable = closed !== null;
    this.notice = message;
    this.#arm();
  }

  #arm(): void {
    this.pauseNotice();
    this.#noticeTimer = setTimeout(() => this.dismissNotice(), this.undoable ? UNDO_MS : NOTICE_MS);
  }

  /** Moves a workspace to `to`; returns its new index, or -1 when it does not exist. */
  move(id: string, to: number): number {
    const moved = moveWorkspace(this.workspaces, id, to);
    if (moved.index >= 0 && moved.workspaces.some((w, i) => w !== this.workspaces[i])) {
      this.workspaces = moved.workspaces;
      this.#save();
    }
    return moved.index;
  }

  exportText(all: boolean): { text: string; name: string } {
    const list = all ? this.workspaces : [this.active];
    const slug = this.active.name
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-|-$/g, '');
    return {
      text: `${JSON.stringify(buildExport(list), null, 2)}\n`,
      name: all ? 'hldl-workspaces.json' : `hldl-workspace-${slug || 'export'}.json`,
    };
  }

  importText(text: string): void {
    const parsed = parseImport(text);
    if (!parsed.ok) return this.say(parsed.error);
    const merged = addImported(this.workspaces, parsed.workspaces, Date.now());
    if (merged.added.length === 0) {
      return this.say(`At most ${MAX_WORKSPACES} workspaces fit; close one first.`);
    }
    this.workspaces = merged.workspaces;
    this.activate(merged.added[0]!.id);
    this.#save();
    const count = merged.added.length;
    const rest = parsed.skipped + merged.left;
    this.say(
      `Imported ${count} ${count === 1 ? 'workspace' : 'workspaces'}${rest > 0 ? `; ${rest} not imported (invalid or no room)` : ''}.`,
    );
  }

  say(message: string): void {
    this.#show(message);
  }

  dismissNotice(): void {
    this.pauseNotice();
    this.#closed = null;
    this.undoable = false;
    this.notice = null;
  }
}

export const workspaces = new WorkspaceStore();
