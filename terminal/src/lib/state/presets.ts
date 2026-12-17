import { panelDef, type PanelKind } from '../panels/registry';
import { type LayoutNode, leaf, split } from './layout';
import { emptyLinks, type LinkColor } from './links';
import { createPanel, type PanelInstance, type Workspace } from './workspace';

type Slot =
  | [kind: PanelKind, link: LinkColor | null]
  | [kind: PanelKind, link: LinkColor | null, settings: Record<string, unknown>];

interface PresetSpec {
  name: string;
  short: string;
  slots: Slot[];
  layout: (ids: string[]) => LayoutNode;
}

const at = (ids: string[], i: number) => leaf(ids[i]!);

export const PRESETS = {
  overview: {
    name: 'Overview',
    short: 'OVR',
    slots: [
      ['CHART', 'amber'],
      ['POS', 'amber'],
      ['FLOW', 'amber'],
      ['LIQ', null],
      ['CHG', null],
    ],
    layout: (ids) =>
      split(
        'row',
        [
          split(
            'col',
            [at(ids, 0), split('row', [at(ids, 1), at(ids, 2)], [0.55, 0.45])],
            [0.62, 0.38],
          ),
          split('col', [at(ids, 3), at(ids, 4)], [0.6, 0.4]),
        ],
        [0.67, 0.33],
      ),
  },
  liquidations: {
    name: 'Liquidations',
    short: 'LIQ',
    slots: [
      ['LIQ', null],
      ['LMAP', 'amber'],
      ['NEAR', null],
      ['LSTAT', null],
      ['WATCH', 'amber'],
    ],
    layout: (ids) =>
      split(
        'row',
        [
          at(ids, 0),
          split('col', [at(ids, 1), at(ids, 2)], [0.55, 0.45]),
          split('col', [at(ids, 3), at(ids, 4)], [0.4, 0.6]),
        ],
        [0.36, 0.4, 0.24],
      ),
  },
  whales: {
    name: 'Whales',
    short: 'WHL',
    slots: [
      ['WHALES', null],
      ['POS', 'amber'],
      ['CHG', null],
      ['WALLET', null],
    ],
    layout: (ids) =>
      split(
        'row',
        [
          split('col', [at(ids, 0), at(ids, 2)]),
          split('col', [at(ids, 1), at(ids, 3)], [0.55, 0.45]),
        ],
        [0.45, 0.55],
      ),
  },
  scalper: {
    name: 'Scalper',
    short: 'SCP',
    slots: [
      ['CHART', 'amber'],
      ['BOOK', 'amber'],
      ['FLOW', 'amber'],
      ['LIQ', 'amber'],
      ['WATCH', 'amber'],
    ],
    layout: (ids) =>
      split(
        'row',
        [
          split('col', [at(ids, 0), at(ids, 2)], [0.68, 0.32]),
          split('col', [at(ids, 1), at(ids, 3)], [0.5, 0.5]),
          at(ids, 4),
        ],
        [0.56, 0.22, 0.22],
      ),
  },
  news: {
    name: 'News',
    short: 'NWS',
    slots: [
      ['NEWS', null, { category: 'crypto' }],
      ['NEWS', null, { category: 'markets' }],
      ['XFEED', null],
    ],
    layout: (ids) =>
      split('row', [split('col', [at(ids, 0), at(ids, 1)], [0.55, 0.45]), at(ids, 2)], [0.6, 0.4]),
  },
} satisfies Record<string, PresetSpec>;

export type PresetName = keyof typeof PRESETS;
export const PRESET_NAMES = Object.keys(PRESETS) as PresetName[];

export function presetWorkspace(preset: PresetName, id: string, name?: string): Workspace {
  const spec: PresetSpec = PRESETS[preset];
  const ids = spec.slots.map((_, i) => `p${i + 1}`);
  const panels: Record<string, PanelInstance> = {};
  spec.slots.forEach(([kind, link, settings], i) => {
    const panelId = ids[i]!;
    const symbol = link === null && panelDef(kind).symbolScoped ? 'BTC' : null;
    const panel = createPanel(kind, panelId, link, symbol);
    panels[panelId] = settings
      ? ({ ...panel, settings: { ...panel.settings, ...settings } } as PanelInstance)
      : panel;
  });
  const links = emptyLinks();
  links.amber = 'BTC';
  return {
    id,
    name: name ?? spec.name,
    root: spec.layout(ids),
    panels,
    links,
    focused: ids[0]!,
  };
}

export function defaultWorkspaces(): Workspace[] {
  return PRESET_NAMES.map((preset) => presetWorkspace(preset, preset));
}

/** Three-letter tab label for narrow headers. */
export function shortName(name: string): string {
  const preset = findPreset(name);
  return preset ? PRESETS[preset].short : name.replace(/\s+/g, '').slice(0, 3).toUpperCase();
}

/**
 * Short codes for a list of names, with a digit added where two would read the same. The digit
 * follows the names in alphabetical order, so moving a tab never changes a code.
 */
export function shortNames(names: readonly string[]): string[] {
  const byName = names
    .map((name, i) => ({ name, i }))
    .sort(
      (a, b) =>
        a.name.localeCompare(b.name, 'en', { numeric: true, sensitivity: 'base' }) || a.i - b.i,
    );
  const seen = new Map<string, number>();
  const codes: string[] = [];
  for (const { name, i } of byName) {
    const code = shortName(name);
    const n = (seen.get(code) ?? 0) + 1;
    seen.set(code, n);
    codes[i] = n === 1 ? code : `${code.slice(0, 2)}${n}`;
  }
  return codes;
}

export function findPreset(name: string): PresetName | null {
  const lower = name.toLowerCase();
  return PRESET_NAMES.find((p) => p === lower || PRESETS[p].name.toLowerCase() === lower) ?? null;
}
