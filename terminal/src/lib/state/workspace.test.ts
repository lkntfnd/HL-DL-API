import { describe, expect, it } from 'vitest';
import { checkRegistry } from '../panels/registry';
import { leaf, split } from './layout';
import { defaultWorkspaces, findPreset, presetWorkspace, shortName, shortNames } from './presets';
import {
  addPanel,
  closePanel,
  createPanel,
  effectiveSymbol,
  moveFocus,
  parsePersisted,
  parseSettings,
  setKind,
  setLink,
  setSymbol,
  splitPanel,
  updateSettings,
  type Workspace,
} from './workspace';

function sample(): Workspace {
  return {
    id: 'w1',
    name: 'Desk',
    root: split('row', [leaf('p1'), leaf('p2')], [0.5, 0.5]),
    panels: {
      p1: createPanel('WATCH', 'p1', 'amber'),
      p2: createPanel('LIQ', 'p2', null, 'ETH'),
    },
    links: { amber: 'BTC', cyan: null, magenta: null, lime: null },
    focused: 'p1',
  };
}

describe('registry', () => {
  it('registers every kind under its own key with a unique mnemonic', () => {
    expect(checkRegistry()).toEqual([]);
  });
});

describe('workspace operations', () => {
  it('sets the symbol of the whole link group for a linked panel', () => {
    const ws = setSymbol(sample(), 'p1', 'SOL');
    expect(ws.links.amber).toBe('SOL');
    expect(ws.panels['p1']?.symbol).toBeNull();
  });

  it('sets the own symbol of an unlinked panel', () => {
    const ws = setSymbol(sample(), 'p2', 'SOL');
    expect(effectiveSymbol(ws, ws.panels['p2']!)).toBe('SOL');
    expect(ws.links.amber).toBe('BTC');
  });

  it('keeps the visible symbol when linking and unlinking', () => {
    const linked = setLink(sample(), 'p2', 'cyan');
    expect(linked.links.cyan).toBe('ETH');
    const joined = setLink(sample(), 'p2', 'amber');
    expect(effectiveSymbol(joined, joined.panels['p2']!)).toBe('BTC');
    const unlinked = setLink(sample(), 'p1', null);
    expect(unlinked.panels['p1']).toMatchObject({ link: null, symbol: 'BTC' });
  });

  it('splits the focused panel into a copy and focuses the copy', () => {
    const ws = splitPanel(sample(), 'p2', 'col');
    expect(ws.focused).toBe('p3');
    expect(ws.panels['p3']).toMatchObject({ kind: 'LIQ', symbol: 'ETH', link: null });
    expect(ws.root).toEqual(
      split('row', [leaf('p1'), split('col', [leaf('p2'), leaf('p3')])], [0.5, 0.5]),
    );
  });

  it('closes a panel, collapses the tree and moves focus to a neighbour', () => {
    const ws = closePanel({ ...sample(), focused: 'p2' }, 'p2');
    expect(ws.root).toEqual(leaf('p1'));
    expect(ws.focused).toBe('p1');
    expect(Object.keys(ws.panels)).toEqual(['p1']);
  });

  it('closing the last panel leaves an empty workspace', () => {
    const one = closePanel(sample(), 'p2');
    expect(closePanel(one, 'p1')).toEqual({ ...one, root: null, panels: {}, focused: null });
  });

  it('fills an empty workspace with the first added panel and links coin panels', () => {
    const empty: Workspace = {
      ...sample(),
      root: null,
      panels: {},
      focused: null,
      links: { amber: null, cyan: null, magenta: null, lime: null },
    };
    const ws = addPanel(empty, 'CHART', 'row');
    expect(ws.root).toEqual(leaf('p1'));
    expect(ws.focused).toBe('p1');
    expect(ws.panels['p1']).toMatchObject({ kind: 'CHART', link: 'amber', symbol: null });
    expect(ws.links.amber).toBe('BTC');
    const two = addPanel(ws, 'LIQ', 'col');
    expect(two.root).toEqual(split('col', [leaf('p1'), leaf('p2')]));
    expect(two.focused).toBe('p2');
    expect(two.panels['p2']).toMatchObject({ kind: 'LIQ', link: 'amber' });
  });

  it('adds a panel that shows every coin without a link', () => {
    const ws = addPanel(sample(), 'HLP', 'row');
    expect(ws.panels['p3']).toMatchObject({ kind: 'HLP', link: null, symbol: null });
    expect(addPanel(sample(), 'POS', 'row').panels['p3']).toMatchObject({
      link: null,
      symbol: null,
    });
    expect(ws.root).toEqual(split('row', [leaf('p1'), leaf('p3'), leaf('p2')], [0.25, 0.25, 0.5]));
  });

  it('leaves an empty workspace unchanged by focus moves, splits and resizes', () => {
    const empty: Workspace = { ...sample(), root: null, panels: {}, focused: null };
    expect(moveFocus(empty, 'right')).toBe(empty);
    expect(splitPanel(empty, 'p1', 'row')).toBe(empty);
  });

  it('replaces the kind and resets settings to the new kind defaults', () => {
    const ws = setKind(sample(), 'p1', 'LIQ');
    expect(ws.panels['p1']).toEqual({
      id: 'p1',
      kind: 'LIQ',
      link: 'amber',
      symbol: null,
      settings: {
        minUsd: 10_000,
        venues: ['hyperliquid', 'binance', 'bybit', 'okx'],
        linkedOnly: false,
        flashUsd: 1_000_000,
      },
    });
  });

  it('validates settings updates against the field list', () => {
    const ws = updateSettings(sample(), 'p2', {
      minUsd: 50_000,
      venues: ['okx', 'bogus', 'binance'],
    });
    expect(ws.panels['p2']?.settings).toMatchObject({ minUsd: 50_000, venues: ['binance', 'okx'] });
    const bad = updateSettings(sample(), 'p2', { minUsd: -5 });
    expect(bad.panels['p2']?.settings).toMatchObject({ minUsd: 10_000 });
  });

  it('moves focus by direction', () => {
    expect(moveFocus(sample(), 'right').focused).toBe('p2');
    expect(moveFocus(sample(), 'left').focused).toBe('p1');
  });
});

describe('parseSettings', () => {
  it('fills defaults for missing or invalid values', () => {
    expect(
      parseSettings('WATCH', { market: 'hip3', sortKey: 'nope', sortDir: 'asc', extra: 1 }),
    ).toEqual({ market: 'hip3', sortKey: 'volume', sortDir: 'asc' });
    expect(parseSettings('WALLET', { address: '0x12' })).toEqual({ address: '' });
  });
});

describe('persistence boundary', () => {
  it('round-trips the presets through JSON', () => {
    const workspaces = defaultWorkspaces();
    const raw = JSON.parse(JSON.stringify({ version: 1, activeId: 'whales', workspaces }));
    expect(parsePersisted(raw)).toEqual({ version: 1, activeId: 'whales', workspaces });
  });

  it.each([
    ['null', null],
    ['a string', 'oops'],
    ['an old version', { version: 0, activeId: 'a', workspaces: [] }],
    [
      'a newer version',
      { version: 2, activeId: 'a', workspaces: [presetWorkspace('overview', 'a')] },
    ],
    ['no workspaces', { version: 1, activeId: 'a', workspaces: [] }],
  ])('rejects %s', (_, raw) => {
    expect(parsePersisted(raw)).toBeNull();
  });

  it('drops a workspace whose tree is broken and keeps the valid ones', () => {
    const good = presetWorkspace('whales', 'good');
    const duplicateLeaf = {
      ...presetWorkspace('overview', 'dup'),
      root: split('row', [leaf('p1'), leaf('p1')]),
    };
    const unknownKind = {
      ...presetWorkspace('overview', 'unknown'),
      panels: { ...presetWorkspace('overview', 'x').panels, p1: { kind: 'TETRIS', link: null } },
    };
    const missingPanel = { ...presetWorkspace('scalper', 'missing'), panels: {} };
    const parsed = parsePersisted(
      JSON.parse(
        JSON.stringify({
          version: 1,
          activeId: 'dup',
          workspaces: [duplicateLeaf, unknownKind, missingPanel, good],
        }),
      ),
    );
    expect(parsed?.workspaces.map((w) => w.id)).toEqual(['good']);
    expect(parsed?.activeId).toBe('good');
  });

  it('repairs soft problems: bad links, focus, sizes and settings', () => {
    const raw = {
      version: 1,
      activeId: 'w1',
      workspaces: [
        {
          id: 'w1',
          name: '  Desk  ',
          root: { type: 'split', dir: 'row', children: [leaf('p1'), leaf('p2')], sizes: [3, 1] },
          panels: {
            p1: { kind: 'WATCH', link: 'amber', symbol: null, settings: { market: 'moon' } },
            p2: { kind: 'LIQ', link: null, symbol: 'not a coin!', settings: { minUsd: 25_000 } },
          },
          links: { amber: 'BTC', cyan: 42, magenta: '<script>', lime: 'ETH' },
          focused: 'p9',
        },
      ],
    };
    const ws = parsePersisted(raw)?.workspaces[0];
    expect(ws?.name).toBe('Desk');
    expect(ws?.root).toEqual(split('row', [leaf('p1'), leaf('p2')], [0.75, 0.25]));
    expect(ws?.links).toEqual({ amber: 'BTC', cyan: null, magenta: null, lime: 'ETH' });
    expect(ws?.focused).toBe('p1');
    expect(ws?.panels['p1']?.settings).toEqual({
      market: 'all',
      sortKey: 'volume',
      sortDir: 'desc',
    });
    expect(ws?.panels['p2']).toMatchObject({ symbol: null, settings: { minUsd: 25_000 } });
  });
});

describe('empty workspaces in storage', () => {
  it('round-trips a workspace without panels', () => {
    const raw = {
      version: 1,
      activeId: 'c',
      workspaces: [
        {
          id: 'c',
          name: 'Custom',
          root: null,
          panels: {},
          links: { amber: 'ETH' },
          focused: null,
        },
      ],
    };
    expect(parsePersisted(JSON.parse(JSON.stringify(raw)))?.workspaces[0]).toEqual({
      id: 'c',
      name: 'Custom',
      root: null,
      panels: {},
      links: { amber: 'ETH', cyan: null, magenta: null, lime: null },
      focused: null,
    });
  });

  it('still rejects a workspace whose root is missing or malformed', () => {
    const base = { id: 'c', name: 'Custom', panels: {}, focused: null };
    expect(parsePersisted({ version: 1, workspaces: [base] })).toBeNull();
    expect(parsePersisted({ version: 1, workspaces: [{ ...base, root: 'leaf' }] })).toBeNull();
  });
});

describe('presets', () => {
  it('gives each workspace a three-letter tab label', () => {
    expect(defaultWorkspaces().map((w) => shortName(w.name))).toEqual([
      'OVR',
      'LIQ',
      'WHL',
      'SCP',
      'NWS',
    ]);
    expect(shortName('my desk')).toBe('MYD');
    expect(shortNames(['Main', 'Main 2', 'Liquidations', 'Liq desk', 'Main 10'])).toEqual([
      'MAI',
      'MA2',
      'LI2',
      'LIQ',
      'MA3',
    ]);
    const names = ['Workspace', 'Workspace 2', 'Workspace 7'];
    expect(shortNames(names)).toEqual(['WOR', 'WO2', 'WO3']);
    expect(shortNames([names[2]!, names[0]!, names[1]!])).toEqual(['WO3', 'WOR', 'WO2']);
  });

  it('finds presets by key or display name', () => {
    expect([findPreset('Overview'), findPreset('scalper'), findPreset('nope')]).toEqual([
      'overview',
      'scalper',
      null,
    ]);
  });
});
