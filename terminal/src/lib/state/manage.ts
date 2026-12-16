import { panelDef } from '../panels/registry';
import { leaf } from './layout';
import { emptyLinks } from './links';
import { findPreset, PRESETS, presetWorkspace, type PresetName } from './presets';
import { createPanel, parseWorkspace, type Workspace } from './workspace';

export const MAX_WORKSPACES = 12;
export const NAME_MAX = 24;
export const IMPORT_MAX_BYTES = 256 * 1024;
export const EXPORT_FORMAT = 'hldl-workspaces';
export const EXPORT_VERSION = 1;

export type Outcome<T> = ({ ok: true } & T) | { ok: false; error: string };

const sameName = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

export function validateName(
  raw: string,
  others: readonly string[],
): { ok: true; name: string } | { ok: false; error: string } {
  const name = raw.trim();
  if (name === '' || name.length > NAME_MAX) {
    return { ok: false, error: `A workspace name is 1 to ${NAME_MAX} characters.` };
  }
  if (others.some((o) => sameName(o, name))) {
    return { ok: false, error: `A workspace named ${name} already exists.` };
  }
  return { ok: true, name };
}

/** `base`, or `base 2`, `base 3`... trimmed so the result still fits NAME_MAX. */
export function uniqueName(base: string, taken: readonly string[]): string {
  const start = base.trim().slice(0, NAME_MAX);
  let name = start;
  for (let n = 2; taken.some((t) => sameName(t, name)); n++) {
    const suffix = ` ${n}`;
    name = `${start.slice(0, NAME_MAX - suffix.length).trimEnd()}${suffix}`;
  }
  return name;
}

export function freshId(taken: ReadonlySet<string>, stamp: number): string {
  const base = `ws-${stamp.toString(36)}`;
  let id = base;
  for (let n = 2; taken.has(id); n++) id = `${base}-${n}`;
  return id;
}

const ids = (list: readonly Workspace[]) => new Set(list.map((w) => w.id));
const names = (list: readonly Workspace[]) => list.map((w) => w.name);

export function blankWorkspace(id: string, name: string): Workspace {
  const kind = 'WATCH';
  return {
    id,
    name,
    root: leaf('p1'),
    panels: { p1: createPanel(kind, 'p1', null, panelDef(kind).symbolScoped ? 'BTC' : null) },
    links: emptyLinks(),
    focused: 'p1',
  };
}

export function emptyWorkspace(id: string, name: string): Workspace {
  return { id, name, root: null, panels: {}, links: emptyLinks(), focused: null };
}

/** What a new workspace starts from: a preset, one quote monitor, or nothing (the panel catalog). */
export type NewTemplate = PresetName | 'blank' | 'custom';

export function createWorkspace(
  list: readonly Workspace[],
  template: NewTemplate,
  stamp: number,
): Outcome<{ workspaces: Workspace[]; workspace: Workspace }> {
  if (list.length >= MAX_WORKSPACES) {
    return { ok: false, error: `At most ${MAX_WORKSPACES} workspaces fit; close one first.` };
  }
  const id = freshId(ids(list), stamp);
  const base =
    template === 'blank' ? 'Workspace' : template === 'custom' ? 'Custom' : PRESETS[template].name;
  const name = uniqueName(base, names(list));
  const workspace =
    template === 'blank'
      ? blankWorkspace(id, name)
      : template === 'custom'
        ? emptyWorkspace(id, name)
        : presetWorkspace(template, id, name);
  return { ok: true, workspaces: [...list, workspace], workspace };
}

export function templateFromWord(word: string): NewTemplate | undefined {
  const lower = word.toLowerCase();
  if (lower === 'blank' || lower === 'custom') return lower;
  return findPreset(word) ?? undefined;
}

export function renameWorkspace(
  list: readonly Workspace[],
  id: string,
  raw: string,
): Outcome<{ workspaces: Workspace[]; name: string }> {
  const target = list.find((w) => w.id === id);
  if (!target) return { ok: false, error: 'That workspace no longer exists.' };
  const checked = validateName(raw, names(list.filter((w) => w.id !== id)));
  if (!checked.ok) return checked;
  return {
    ok: true,
    name: checked.name,
    workspaces: list.map((w) => (w.id === id ? { ...w, name: checked.name } : w)),
  };
}

export interface Removed {
  workspace: Workspace;
  index: number;
  wasActive: boolean;
}

export function removeWorkspace(
  list: readonly Workspace[],
  activeId: string,
  id: string,
): Outcome<{ workspaces: Workspace[]; activeId: string; removed: Removed }> {
  const index = list.findIndex((w) => w.id === id);
  const workspace = list[index];
  if (!workspace) return { ok: false, error: 'That workspace no longer exists.' };
  if (list.length === 1) return { ok: false, error: 'The last workspace stays open.' };
  const workspaces = list.filter((w) => w.id !== id);
  const wasActive = id === activeId;
  const next = wasActive ? workspaces[Math.min(index, workspaces.length - 1)]!.id : activeId;
  return { ok: true, workspaces, activeId: next, removed: { workspace, index, wasActive } };
}

export function restoreWorkspace(
  list: readonly Workspace[],
  activeId: string,
  removed: Removed,
  stamp: number,
): Outcome<{ workspaces: Workspace[]; activeId: string }> {
  if (list.length >= MAX_WORKSPACES) {
    return { ok: false, error: `At most ${MAX_WORKSPACES} workspaces fit; close one first.` };
  }
  const taken = ids(list);
  const clash = taken.has(removed.workspace.id);
  const workspace: Workspace = {
    ...removed.workspace,
    id: clash ? freshId(taken, stamp) : removed.workspace.id,
    name: uniqueName(removed.workspace.name, names(list)),
  };
  const workspaces = [...list];
  workspaces.splice(Math.min(removed.index, workspaces.length), 0, workspace);
  return { ok: true, workspaces, activeId: removed.wasActive ? workspace.id : activeId };
}

export function moveWorkspace(
  list: readonly Workspace[],
  id: string,
  to: number,
): { workspaces: Workspace[]; index: number } {
  const from = list.findIndex((w) => w.id === id);
  const target = Math.max(0, Math.min(list.length - 1, to));
  if (from < 0 || from === target) return { workspaces: [...list], index: from };
  const workspaces = [...list];
  const [item] = workspaces.splice(from, 1);
  workspaces.splice(target, 0, item!);
  return { workspaces, index: target };
}

/** Final index for a tab dropped at `x`, given the horizontal midpoints of all tabs in order. */
export function dropIndex(midpoints: readonly number[], from: number, x: number): number {
  return midpoints.filter((m, i) => i !== from && m < x).length;
}

export interface ExportFile {
  format: typeof EXPORT_FORMAT;
  version: typeof EXPORT_VERSION;
  workspaces: Workspace[];
}

export function buildExport(list: readonly Workspace[]): ExportFile {
  return { format: EXPORT_FORMAT, version: EXPORT_VERSION, workspaces: [...list] };
}

const isRecord = (v: unknown): v is Record<string, unknown> =>
  typeof v === 'object' && v !== null && !Array.isArray(v);

export function parseImport(text: string): Outcome<{ workspaces: Workspace[]; skipped: number }> {
  if (new TextEncoder().encode(text).length > IMPORT_MAX_BYTES) {
    return { ok: false, error: `The file is larger than ${IMPORT_MAX_BYTES / 1024} KiB.` };
  }
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return { ok: false, error: 'The file is not valid JSON.' };
  }
  if (!isRecord(raw) || raw['format'] !== EXPORT_FORMAT) {
    return { ok: false, error: `The file is not a ${EXPORT_FORMAT} export.` };
  }
  if (raw['version'] !== EXPORT_VERSION) {
    return {
      ok: false,
      error: `Export version ${String(raw['version'])} is not supported; this terminal reads version ${EXPORT_VERSION}.`,
    };
  }
  const list = raw['workspaces'];
  if (!Array.isArray(list)) return { ok: false, error: 'The file has no workspaces list.' };
  const workspaces: Workspace[] = [];
  for (const item of list.slice(0, MAX_WORKSPACES)) {
    const ws = parseWorkspace(item, 'WATCH');
    if (ws) workspaces.push(ws);
  }
  if (workspaces.length === 0) return { ok: false, error: 'The file has no usable workspaces.' };
  return { ok: true, workspaces, skipped: list.length - workspaces.length };
}

/** Appends imported workspaces under fresh ids and unique names; never touches existing ones. */
export function addImported(
  list: readonly Workspace[],
  imported: readonly Workspace[],
  stamp: number,
): { workspaces: Workspace[]; added: Workspace[]; left: number } {
  const taken = ids(list);
  const used = names(list);
  const added: Workspace[] = [];
  for (const ws of imported.slice(0, Math.max(0, MAX_WORKSPACES - list.length))) {
    const id = freshId(taken, stamp);
    taken.add(id);
    const name = uniqueName(ws.name, used);
    used.push(name);
    added.push({ ...ws, id, name });
  }
  return { workspaces: [...list, ...added], added, left: imported.length - added.length };
}
