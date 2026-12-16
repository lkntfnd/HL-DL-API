import { describe, expect, it } from 'vitest';
import { PANEL_KINDS } from '../panels/registry';
import { bestMatch, catalogEntries, GROUPS, searchCatalog } from './catalog';

describe('panel catalog', () => {
  const entries = catalogEntries();

  it('lists every registered kind once, each in a known group', () => {
    expect(entries.map((e) => e.kind).sort()).toEqual([...PANEL_KINDS].sort());
    for (const e of entries) expect(GROUPS).toContain(e.group);
  });

  it('carries the mnemonic, title and group of a panel', () => {
    const [entry] = catalogEntries(['BOOK']);
    expect(entry).toMatchObject({ mnemonic: 'BOOK', title: 'Order book', group: 'Market' });
  });

  it('groups results in a fixed order', () => {
    const groups = searchCatalog(entries, '').map((g) => g.group);
    expect(groups).toEqual(GROUPS.filter((g) => groups.includes(g)));
    expect(groups.slice(0, 5)).toEqual([
      'Market',
      'Liquidations',
      'Wallets',
      'Cohorts',
      'News and social',
    ]);
  });

  it('matches every word against mnemonic, title, description and group', () => {
    const kinds = (q: string) =>
      searchCatalog(entries, q).flatMap((g) => g.entries.map((e) => e.kind));
    expect(kinds('lmap')).toEqual(['LMAP']);
    expect(kinds('order book')).toContain('BOOK');
    expect(kinds('wallets')).toEqual(expect.arrayContaining(['POS', 'CHG', 'WHALES', 'WALLET']));
    expect(kinds('zzz')).toEqual([]);
  });

  it('puts a mnemonic prefix match first within its group', () => {
    const liq = searchCatalog(entries, 'liq').find((g) => g.group === 'Liquidations');
    expect(liq?.entries[0]?.kind).toBe('LIQ');
  });

  it('highlights the exact or prefix mnemonic match even when another group comes first', () => {
    const flat = (q: string) => searchCatalog(entries, q).flatMap((g) => g.entries);
    const pick = (q: string) => flat(q)[bestMatch(flat(q), q)]?.kind;
    expect(pick('liq')).toBe('LIQ');
    expect(pick('lm')).toBe('LMAP');
    expect(pick('')).toBe('WATCH');
    expect(pick('order book')).toBe('BOOK');
  });
});
