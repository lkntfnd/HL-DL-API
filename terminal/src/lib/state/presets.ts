import { panelDef, type PanelKind } from '../panels/registry';
import { type LayoutNode, leaf, split } from './layout';
import { emptyLinks, type LinkColor } from './links';
import { createPanel, type PanelInstance, type Workspace } from './workspace';

type Slot = [kind: PanelKind, link: LinkColor | null];

interface PresetSpec {
  name: string;
  slots: Slot[];
  layout: (ids: string[]) => LayoutNode;
}

const at = (ids: string[], i: number) => leaf(ids[i]!);

export const PRESETS = {
  overview: {
    name: 'Overview',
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
} satisfies Record<string, PresetSpec>;

export type PresetName = keyof typeof PRESETS;
export const PRESET_NAMES = Object.keys(PRESETS) as PresetName[];

export function presetWorkspace(preset: PresetName, id: string, name?: string): Workspace {
  const spec: PresetSpec = PRESETS[preset];
  const ids = spec.slots.map((_, i) => `p${i + 1}`);
  const panels: Record<string, PanelInstance> = {};
  spec.slots.forEach(([kind, link], i) => {
    const panelId = ids[i]!;
    const symbol = link === null && panelDef(kind).symbolScoped ? 'BTC' : null;
    panels[panelId] = createPanel(kind, panelId, link, symbol);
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

export function findPreset(name: string): PresetName | null {
  const lower = name.toLowerCase();
  return PRESET_NAMES.find((p) => p === lower || PRESETS[p].name.toLowerCase() === lower) ?? null;
}
