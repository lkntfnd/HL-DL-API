import type { AnyField, PanelInstanceOf, SettingValue } from '../panels/define';
import { isPanelKind, panelDef, type PanelKind, type SettingsOf } from '../panels/registry';
import {
  type Direction,
  type LayoutNode,
  leaf,
  leaves,
  neighbour,
  removeLeaf,
  resize,
  type SplitDir,
  splitLeaf,
} from './layout';
import { emptyLinks, isCoin, isLinkColor, LINK_COLORS, type LinkColor, type Links } from './links';

export type PanelInstance = { [K in PanelKind]: PanelInstanceOf<K, SettingsOf<K>> }[PanelKind];

/** An empty workspace has no root, no panels and no focused panel; it shows the add-panel catalog. */
export interface Workspace {
  id: string;
  name: string;
  root: LayoutNode | null;
  panels: Record<string, PanelInstance>;
  links: Links;
  focused: string | null;
}

export function createPanel(
  kind: PanelKind,
  id: string,
  link: LinkColor | null = null,
  symbol: string | null = null,
): PanelInstance {
  const settings = { ...panelDef(kind).defaultSettings };
  return { id, kind, link, symbol, settings } as PanelInstance;
}

export function effectiveSymbol(ws: Workspace, panel: PanelInstance): string | null {
  return panel.link ? ws.links[panel.link] : panel.symbol;
}

export function nextPanelId(ws: Workspace): string {
  let n = Object.keys(ws.panels).length + 1;
  while (ws.panels[`p${n}`]) n++;
  return `p${n}`;
}

function withPanel(ws: Workspace, panel: PanelInstance): Workspace {
  return { ...ws, panels: { ...ws.panels, [panel.id]: panel } };
}

export function focusPanel(ws: Workspace, id: string): Workspace {
  return ws.panels[id] && ws.focused !== id ? { ...ws, focused: id } : ws;
}

export function moveFocus(ws: Workspace, direction: Direction): Workspace {
  if (!ws.root || ws.focused === null) return ws;
  const target = neighbour(ws.root, ws.focused, direction);
  return target ? { ...ws, focused: target } : ws;
}

export function splitPanel(ws: Workspace, id: string, dir: SplitDir): Workspace {
  const source = ws.panels[id];
  if (!source || !ws.root) return ws;
  const newId = nextPanelId(ws);
  const copy = { ...source, id: newId, settings: { ...source.settings } } as PanelInstance;
  return {
    ...withPanel(ws, copy),
    root: splitLeaf(ws.root, id, dir, newId),
    focused: newId,
  };
}

export function closePanel(ws: Workspace, id: string): Workspace {
  if (!ws.panels[id] || !ws.root) return ws;
  const root = removeLeaf(ws.root, id);
  const panels = { ...ws.panels };
  delete panels[id];
  if (root === null) return { ...ws, root: null, panels, focused: null };
  const focused =
    ws.focused === id
      ? (neighbour(ws.root, id, 'left') ??
        neighbour(ws.root, id, 'up') ??
        neighbour(ws.root, id, 'right') ??
        neighbour(ws.root, id, 'down') ??
        leaves(root)[0] ??
        '')
      : ws.focused;
  return { ...ws, root, panels, focused };
}

export function setKind(ws: Workspace, id: string, kind: PanelKind): Workspace {
  const panel = ws.panels[id];
  if (!panel || panel.kind === kind) return ws;
  return withPanel(ws, createPanel(kind, id, panel.link, panel.symbol));
}

export function setSymbol(ws: Workspace, id: string, symbol: string | null): Workspace {
  const panel = ws.panels[id];
  if (!panel) return ws;
  if (panel.link) return { ...ws, links: { ...ws.links, [panel.link]: symbol } };
  return withPanel(ws, { ...panel, symbol });
}

export function setLink(ws: Workspace, id: string, link: LinkColor | null): Workspace {
  const panel = ws.panels[id];
  if (!panel || panel.link === link) return ws;
  const current = effectiveSymbol(ws, panel);
  const links = link && ws.links[link] === null ? { ...ws.links, [link]: current } : ws.links;
  return { ...withPanel(ws, { ...panel, link, symbol: current }), links };
}

export function updateSettings(
  ws: Workspace,
  id: string,
  patch: Readonly<Record<string, SettingValue>>,
): Workspace {
  const panel = ws.panels[id];
  if (!panel) return ws;
  const settings = parseSettings(panel.kind, { ...panel.settings, ...patch });
  return withPanel(ws, { ...panel, settings } as PanelInstance);
}

export function resizeSplit(
  ws: Workspace,
  path: readonly number[],
  index: number,
  delta: number,
): Workspace {
  return ws.root ? { ...ws, root: resize(ws.root, path, index, delta) } : ws;
}

/**
 * Adds a panel of `kind`: it fills an empty workspace, otherwise it splits the focused panel.
 * Coin panels join the amber link group so they follow the workspace coin; tapes that can show
 * every coin start unlinked and show every coin.
 */
export function addPanel(ws: Workspace, kind: PanelKind, dir: SplitDir): Workspace {
  const id = nextPanelId(ws);
  const def: { symbolScoped: boolean; allCoinsWithoutSymbol?: boolean } = panelDef(kind);
  const scoped = def.symbolScoped && def.allCoinsWithoutSymbol !== true;
  const links = scoped && ws.links.amber === null ? { ...ws.links, amber: 'BTC' } : ws.links;
  const panel = createPanel(kind, id, scoped ? 'amber' : null);
  const root = ws.root && ws.focused !== null ? splitLeaf(ws.root, ws.focused, dir, id) : leaf(id);
  return { ...withPanel(ws, panel), root, links, focused: id };
}

function parseField(field: AnyField, raw: unknown, fallback: SettingValue): SettingValue {
  switch (field.type) {
    case 'bool':
      return typeof raw === 'boolean' ? raw : fallback;
    case 'number':
      return typeof raw === 'number' && Number.isFinite(raw) && raw >= field.min && raw <= field.max
        ? raw
        : fallback;
    case 'enum':
      return field.options.some((o) => o.value === raw) ? (raw as string) : fallback;
    case 'text':
      return typeof raw === 'string' && (raw === '' || field.pattern.test(raw)) ? raw : fallback;
    case 'flags': {
      if (!Array.isArray(raw)) return fallback;
      const allowed = new Set(field.options.map((o) => o.value));
      return field.options.map((o) => o.value).filter((v) => raw.includes(v) && allowed.has(v));
    }
  }
}

export function parseSettings<K extends PanelKind>(kind: K, raw: unknown): SettingsOf<K> {
  const def = panelDef(kind);
  const source = typeof raw === 'object' && raw !== null ? (raw as Record<string, unknown>) : {};
  const defaults = def.defaultSettings as Record<string, SettingValue>;
  const fields = def.fields as Record<string, AnyField>;
  const out: Record<string, SettingValue> = {};
  for (const [key, fallback] of Object.entries(defaults)) {
    const field = fields[key];
    out[key] = field ? parseField(field, source[key], fallback) : fallback;
  }
  return out as SettingsOf<K>;
}

const isRecord = (v: unknown): v is Record<string, unknown> =>
  typeof v === 'object' && v !== null && !Array.isArray(v);

function parseNode(raw: unknown, seen: Set<string>, depth = 0): LayoutNode | null {
  if (!isRecord(raw) || depth > 12) return null;
  if (raw['type'] === 'leaf') {
    const id = raw['panelId'];
    if (typeof id !== 'string' || seen.has(id)) return null;
    seen.add(id);
    return { type: 'leaf', panelId: id };
  }
  if (raw['type'] !== 'split') return null;
  const dir = raw['dir'];
  const children = raw['children'];
  const sizes = raw['sizes'];
  if ((dir !== 'row' && dir !== 'col') || !Array.isArray(children) || !Array.isArray(sizes)) {
    return null;
  }
  if (children.length < 2 || sizes.length !== children.length) return null;
  if (!sizes.every((s) => typeof s === 'number' && Number.isFinite(s) && s > 0)) return null;
  const parsed: LayoutNode[] = [];
  for (const child of children) {
    const node = parseNode(child, seen, depth + 1);
    if (!node) return null;
    parsed.push(node);
  }
  const total = (sizes as number[]).reduce((a, b) => a + b, 0);
  return { type: 'split', dir, children: parsed, sizes: (sizes as number[]).map((s) => s / total) };
}

function parsePanel(id: string, raw: unknown, fallbackKind?: PanelKind): PanelInstance | null {
  if (!isRecord(raw)) return null;
  const rawKind = raw['kind'];
  const known = isPanelKind(rawKind);
  const kind = isPanelKind(rawKind) ? rawKind : fallbackKind;
  if (kind === undefined) return null;
  const link = raw['link'] === null || raw['link'] === undefined ? null : raw['link'];
  if (link !== null && !isLinkColor(link)) return null;
  const symbol = isCoin(raw['symbol']) ? raw['symbol'] : null;
  return {
    id,
    kind,
    link,
    symbol,
    settings: parseSettings(kind, known ? raw['settings'] : undefined),
  } as PanelInstance;
}

/** With `fallbackKind`, a panel of an unknown kind becomes that kind with default settings instead of failing the workspace. */
export function parseWorkspace(raw: unknown, fallbackKind?: PanelKind): Workspace | null {
  if (!isRecord(raw)) return null;
  const { id, name } = raw;
  if (typeof id !== 'string' || id === '' || typeof name !== 'string' || name.trim() === '') {
    return null;
  }
  const links = emptyLinks();
  const rawLinks = isRecord(raw['links']) ? raw['links'] : {};
  for (const color of LINK_COLORS) {
    const value = rawLinks[color];
    links[color] = isCoin(value) ? value : null;
  }
  const label = name.trim().slice(0, 24);
  if (raw['root'] === null) {
    return { id, name: label, root: null, panels: {}, links, focused: null };
  }
  const seen = new Set<string>();
  const root = parseNode(raw['root'], seen);
  if (!root || !isRecord(raw['panels'])) return null;
  const rawPanels = raw['panels'];
  const panels: Record<string, PanelInstance> = {};
  for (const panelId of seen) {
    const panel = parsePanel(panelId, rawPanels[panelId], fallbackKind);
    if (!panel) return null;
    panels[panelId] = panel;
  }
  const focused =
    typeof raw['focused'] === 'string' && seen.has(raw['focused'])
      ? raw['focused']
      : leaves(root)[0]!;
  return { id, name: label, root, panels, links, focused };
}

export const STORAGE_VERSION = 1;

export interface Persisted {
  version: typeof STORAGE_VERSION;
  activeId: string;
  workspaces: Workspace[];
}

export function parsePersisted(raw: unknown): Persisted | null {
  if (!isRecord(raw) || raw['version'] !== STORAGE_VERSION) return null;
  const list = raw['workspaces'];
  if (!Array.isArray(list)) return null;
  const ids = new Set<string>();
  const workspaces: Workspace[] = [];
  for (const item of list.slice(0, 12)) {
    const ws = parseWorkspace(item);
    if (ws && !ids.has(ws.id)) {
      ids.add(ws.id);
      workspaces.push(ws);
    }
  }
  if (workspaces.length === 0) return null;
  const activeId =
    typeof raw['activeId'] === 'string' && ids.has(raw['activeId'])
      ? raw['activeId']
      : workspaces[0]!.id;
  return { version: STORAGE_VERSION, activeId, workspaces };
}
