import type { SettingValue } from '../panels/define';
import type { PanelKind } from '../panels/registry';
import type { Direction, SplitDir } from './layout';
import type { LinkColor } from './links';
import { defaultWorkspaces, findPreset, PRESETS, presetWorkspace } from './presets';
import {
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
export const MAX_WORKSPACES = 12;

class WorkspaceStore {
  workspaces = $state.raw<Workspace[]>(defaultWorkspaces());
  activeId = $state('overview');
  notice = $state<string | null>(null);
  #saveTimer: ReturnType<typeof setTimeout> | null = null;

  get active(): Workspace {
    return this.workspaces.find((w) => w.id === this.activeId) ?? this.workspaces[0]!;
  }

  load(): void {
    let raw: string | null = null;
    try {
      raw = window.localStorage.getItem(STORAGE_KEY);
    } catch {
      this.notice =
        'This browser blocks local storage; workspace changes last until the tab closes.';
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
      this.notice = 'Saved workspaces could not be read, so the presets were loaded.';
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
        this.notice = 'Workspaces could not be saved: local storage is full or blocked.';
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
    this.#update((ws) => splitPanel(ws, panelId, dir));
  }

  close(panelId = this.active.focused): boolean {
    const before = this.active;
    this.#update((ws) => closePanel(ws, panelId));
    return this.active !== before;
  }

  setKind(kind: PanelKind, panelId = this.active.focused): void {
    this.#update((ws) => setKind(ws, panelId, kind));
  }

  setSymbol(symbol: string | null, panelId = this.active.focused): void {
    this.#update((ws) => setSymbol(ws, panelId, symbol));
  }

  setLink(link: LinkColor | null, panelId = this.active.focused): void {
    this.#update((ws) => setLink(ws, panelId, link));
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
    if (this.workspaces.length >= MAX_WORKSPACES) {
      return `At most ${MAX_WORKSPACES} workspaces fit; close one first.`;
    }
    const id = `${preset}-${Date.now().toString(36)}`;
    this.workspaces = [...this.workspaces, presetWorkspace(preset, id, PRESETS[preset].name)];
    this.activate(id);
    return null;
  }

  dismissNotice(): void {
    this.notice = null;
  }
}

export const workspaces = new WorkspaceStore();
