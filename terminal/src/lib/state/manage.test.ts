import { describe, expect, it } from 'vitest';
import {
  addImported,
  buildExport,
  createWorkspace,
  dropIndex,
  freshId,
  IMPORT_MAX_BYTES,
  moveWorkspace,
  parseImport,
  removeWorkspace,
  renameWorkspace,
  restoreWorkspace,
  templateFromWord,
  uniqueName,
  validateName,
} from './manage';
import { presetWorkspace } from './presets';
import { parseWorkspace, type Workspace } from './workspace';

// A fixed four-workspace fixture, so adding a preset to the defaults does not rewrite these tests.
const list = (): Workspace[] =>
  (['overview', 'liquidations', 'whales', 'scalper'] as const).map((p) => presetWorkspace(p, p));
const idsOf = (l: readonly Workspace[]) => l.map((w) => w.id);
const namesOf = (l: readonly Workspace[]) => l.map((w) => w.name);

describe('names', () => {
  it('trims and accepts 1 to 24 characters', () => {
    expect(validateName('  Desk  ', [])).toEqual({ ok: true, name: 'Desk' });
    expect(validateName('x'.repeat(24), [])).toEqual({ ok: true, name: 'x'.repeat(24) });
  });

  it.each(['', '   ', 'x'.repeat(25)])('rejects %j', (raw) => {
    expect(validateName(raw, [])).toEqual({
      ok: false,
      error: 'A workspace name is 1 to 24 characters.',
    });
  });

  it('rejects a name another workspace has, ignoring case', () => {
    expect(validateName('whales', ['Overview', 'Whales'])).toEqual({
      ok: false,
      error: 'A workspace named whales already exists.',
    });
  });

  it('suffixes a taken name and keeps it within 24 characters', () => {
    expect(uniqueName('Whales', ['Whales'])).toBe('Whales 2');
    expect(uniqueName('Whales', ['Whales', 'Whales 2'])).toBe('Whales 3');
    expect(uniqueName('x'.repeat(24), ['x'.repeat(24)])).toBe(`${'x'.repeat(22)} 2`);
  });
});

describe('rename', () => {
  it('renames in place and keeps the order', () => {
    const r = renameWorkspace(list(), 'whales', '  Big fish ');
    expect(r.ok && namesOf(r.workspaces)).toEqual([
      'Overview',
      'Liquidations',
      'Big fish',
      'Scalper',
    ]);
  });

  it('allows keeping the same name and refuses a clash or an unknown id', () => {
    expect(renameWorkspace(list(), 'whales', 'Whales').ok).toBe(true);
    expect(renameWorkspace(list(), 'whales', 'scalper')).toEqual({
      ok: false,
      error: 'A workspace named scalper already exists.',
    });
    expect(renameWorkspace(list(), 'nope', 'A')).toEqual({
      ok: false,
      error: 'That workspace no longer exists.',
    });
  });
});

describe('create', () => {
  it('adds a preset workspace under a fresh id and a unique name', () => {
    const made = createWorkspace(list(), 'whales', 1_000);
    expect(made.ok && made.workspace.id).toBe('ws-rs');
    expect(made.ok && made.workspace.name).toBe('Whales 2');
    expect(made.ok && made.workspaces.length).toBe(5);
  });

  it('adds a blank workspace with one quote monitor', () => {
    const made = createWorkspace(list(), 'blank', 1_000);
    expect(made.ok && made.workspace.name).toBe('Workspace');
    expect(made.ok && Object.values(made.workspace.panels).map((p) => p.kind)).toEqual(['WATCH']);
    expect(made.ok && made.workspace.root).toEqual({ type: 'leaf', panelId: 'p1' });
  });

  it('adds an empty custom workspace that exports and imports intact', () => {
    const made = createWorkspace(list(), 'custom', 1_000);
    expect(made.ok && made.workspace).toEqual({
      id: 'ws-rs',
      name: 'Custom',
      root: null,
      panels: {},
      links: { amber: null, cyan: null, magenta: null, lime: null },
      focused: null,
    });
    if (!made.ok) return;
    const parsed = parseImport(JSON.stringify(buildExport([made.workspace])));
    expect(parsed.ok && parsed.workspaces[0]).toEqual(made.workspace);
  });

  it.each([
    ['blank', 'blank'],
    ['CUSTOM', 'custom'],
    ['Scalper', 'scalper'],
    ['nope', undefined],
  ])('reads NEW %s as %s', (word, template) => {
    expect(templateFromWord(word)).toBe(template);
  });

  it('stops at 12 workspaces', () => {
    let l = list();
    for (let i = 0; i < 8; i++) {
      const made = createWorkspace(l, 'blank', i);
      if (made.ok) l = made.workspaces;
    }
    expect(l.length).toBe(12);
    expect(createWorkspace(l, 'blank', 99)).toEqual({
      ok: false,
      error: 'At most 12 workspaces fit; close one first.',
    });
  });
});

describe('close and undo', () => {
  it('moves to the workspace that takes the closed index', () => {
    const r = removeWorkspace(list(), 'liquidations', 'liquidations');
    expect(r.ok && idsOf(r.workspaces)).toEqual(['overview', 'whales', 'scalper']);
    expect(r.ok && r.activeId).toBe('whales');
    expect(r.ok && r.removed.index).toBe(1);
  });

  it('moves to the previous workspace when the last one is closed', () => {
    const r = removeWorkspace(list(), 'scalper', 'scalper');
    expect(r.ok && r.activeId).toBe('whales');
  });

  it('keeps the active workspace when another one is closed', () => {
    const r = removeWorkspace(list(), 'scalper', 'overview');
    expect(r.ok && r.activeId).toBe('scalper');
  });

  it('refuses to close the last workspace', () => {
    const one = list().slice(0, 1);
    expect(removeWorkspace(one, 'overview', 'overview')).toEqual({
      ok: false,
      error: 'The last workspace stays open.',
    });
  });

  it('restores the workspace at its index and re-activates it when it was active', () => {
    const r = removeWorkspace(list(), 'liquidations', 'liquidations');
    if (!r.ok) throw new Error('remove failed');
    const back = restoreWorkspace(r.workspaces, r.activeId, r.removed, 1);
    expect(back.ok && idsOf(back.workspaces)).toEqual([
      'overview',
      'liquidations',
      'whales',
      'scalper',
    ]);
    expect(back.ok && back.activeId).toBe('liquidations');
  });

  it('restores an inactive workspace without changing the active one', () => {
    const r = removeWorkspace(list(), 'scalper', 'overview');
    if (!r.ok) throw new Error('remove failed');
    const back = restoreWorkspace(r.workspaces, r.activeId, r.removed, 1);
    expect(back.ok && idsOf(back.workspaces)).toEqual([
      'overview',
      'liquidations',
      'whales',
      'scalper',
    ]);
    expect(back.ok && back.activeId).toBe('scalper');
  });

  it('clamps the index when the list shrank and renames on a name clash', () => {
    const r = removeWorkspace(list(), 'scalper', 'scalper');
    if (!r.ok) throw new Error('remove failed');
    const shrunk = r.workspaces.slice(0, 1);
    const taken = [...shrunk, { ...r.removed.workspace, id: 'other' }];
    const back = restoreWorkspace(taken, 'overview', r.removed, 5);
    expect(back.ok && namesOf(back.workspaces)).toEqual(['Overview', 'Scalper', 'Scalper 2']);
    expect(back.ok && idsOf(back.workspaces)).toEqual(['overview', 'other', 'scalper']);
  });
});

describe('reorder', () => {
  it('moves a workspace to an index', () => {
    expect(idsOf(moveWorkspace(list(), 'overview', 2).workspaces)).toEqual([
      'liquidations',
      'whales',
      'overview',
      'scalper',
    ]);
    expect(idsOf(moveWorkspace(list(), 'scalper', 0).workspaces)).toEqual([
      'scalper',
      'overview',
      'liquidations',
      'whales',
    ]);
  });

  it('clamps at the ends and ignores unknown ids', () => {
    expect(moveWorkspace(list(), 'overview', -1).index).toBe(0);
    expect(moveWorkspace(list(), 'scalper', 9).index).toBe(3);
    expect(moveWorkspace(list(), 'nope', 1).index).toBe(-1);
  });

  it('finds the drop slot from tab midpoints', () => {
    const mids = [50, 150, 250, 350];
    expect(dropIndex(mids, 0, 260)).toBe(2);
    expect(dropIndex(mids, 3, 10)).toBe(0);
    expect(dropIndex(mids, 1, 160)).toBe(1);
    expect(dropIndex(mids, 1, 900)).toBe(3);
  });
});

describe('export', () => {
  it('wraps the workspaces in the versioned format', () => {
    const one = list().slice(0, 1);
    const file = buildExport(one);
    expect(file.format).toBe('hldl-workspaces');
    expect(file.version).toBe(1);
    expect(file.workspaces).toEqual(one);
    expect(Object.keys(JSON.parse(JSON.stringify(file)))).toEqual([
      'format',
      'version',
      'workspaces',
    ]);
  });

  it('round-trips through import', () => {
    const file = JSON.stringify(buildExport(list()));
    const r = parseImport(file);
    expect(r.ok && r.workspaces).toEqual(list());
  });
});

describe('import', () => {
  const file = (over: Record<string, unknown> = {}) =>
    JSON.stringify({
      format: 'hldl-workspaces',
      version: 1,
      workspaces: list().slice(0, 1),
      ...over,
    });

  it('rejects text that is not JSON', () => {
    expect(parseImport('{nope')).toEqual({ ok: false, error: 'The file is not valid JSON.' });
  });

  it('rejects another format', () => {
    expect(parseImport(file({ format: 'other' }))).toEqual({
      ok: false,
      error: 'The file is not a hldl-workspaces export.',
    });
    expect(parseImport('[]').ok).toBe(false);
  });

  it('rejects another version and names it', () => {
    expect(parseImport(file({ version: 2 }))).toEqual({
      ok: false,
      error: 'Export version 2 is not supported; this terminal reads version 1.',
    });
  });

  it('rejects a file over 256 KiB', () => {
    const big = file({ pad: 'x'.repeat(IMPORT_MAX_BYTES) });
    expect(parseImport(big)).toEqual({ ok: false, error: 'The file is larger than 256 KiB.' });
  });

  it('rejects a file without usable workspaces', () => {
    expect(parseImport(file({ workspaces: 'x' }))).toEqual({
      ok: false,
      error: 'The file has no workspaces list.',
    });
    expect(parseImport(file({ workspaces: [{ id: 'a' }, 7] }))).toEqual({
      ok: false,
      error: 'The file has no usable workspaces.',
    });
  });

  it('keeps valid workspaces and counts the skipped ones', () => {
    const r = parseImport(file({ workspaces: [list()[0], { id: 'bad' }] }));
    expect(r.ok && r.workspaces.length).toBe(1);
    expect(r.ok && r.skipped).toBe(1);
  });

  it('turns a panel of an unknown kind into a quote monitor with default settings', () => {
    const ws = JSON.parse(JSON.stringify(presetWorkspace('whales', 'w', 'W')));
    ws.panels.p1 = { id: 'p1', kind: 'FUTURE', link: 'cyan', symbol: 'ETH', settings: { a: 1 } };
    const r = parseImport(file({ workspaces: [ws] }));
    const panel = r.ok ? r.workspaces[0]?.panels['p1'] : undefined;
    expect(panel).toMatchObject({ kind: 'WATCH', link: 'cyan', symbol: 'ETH' });
    expect(Object.keys(r.ok ? r.workspaces[0]!.panels : {}).sort()).toEqual([
      'p1',
      'p2',
      'p3',
      'p4',
    ]);
  });

  it('still rejects an unknown kind at the localStorage boundary', () => {
    const ws = JSON.parse(JSON.stringify(presetWorkspace('whales', 'w', 'W')));
    ws.panels.p1.kind = 'FUTURE';
    expect(parseWorkspace(ws)).toBeNull();
  });
});

describe('fresh ids', () => {
  it('derives an id from the stamp and avoids taken ones', () => {
    expect(freshId(new Set(), 36)).toBe('ws-10');
    expect(freshId(new Set(['ws-10']), 36)).toBe('ws-10-2');
  });

  it('gives imported workspaces new ids and unique names, leaving existing ones alone', () => {
    const existing = list();
    const imported = list().slice(0, 2);
    const out = addImported(existing, imported, 36);
    expect(idsOf(out.workspaces)).toEqual([
      'overview',
      'liquidations',
      'whales',
      'scalper',
      'ws-10',
      'ws-10-2',
    ]);
    expect(namesOf(out.workspaces)).toEqual([
      'Overview',
      'Liquidations',
      'Whales',
      'Scalper',
      'Overview 2',
      'Liquidations 2',
    ]);
    expect(out.workspaces.slice(0, 4)).toEqual(existing);
    expect(out.left).toBe(0);
  });

  it('adds only what fits under 12 and reports the rest', () => {
    const big = Array.from({ length: 12 }, (_, i) => presetWorkspace('whales', `x${i}`, `N${i}`));
    const out = addImported(list(), big, 1);
    expect(out.workspaces.length).toBe(12);
    expect(out.added.length).toBe(8);
    expect(out.left).toBe(4);
  });
});
