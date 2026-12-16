import { PANEL_KINDS, panelDef, type PanelKind } from '../panels/registry';

export const GROUPS = [
  'Market',
  'Liquidations',
  'Wallets',
  'Cohorts',
  'News and social',
  'System',
] as const;
export type Group = (typeof GROUPS)[number];

// Keyed by string so kinds registered later fall back to Market instead of failing the build.
const GROUP_OF: Readonly<Record<string, Group>> = {
  WATCH: 'Market',
  CHART: 'Market',
  BOOK: 'Market',
  FLOW: 'Market',
  OI: 'Market',
  FUND: 'Market',
  MOVERS: 'Market',
  VPROF: 'Market',
  LIQ: 'Liquidations',
  LMAP: 'Liquidations',
  NEAR: 'Liquidations',
  LSTAT: 'Liquidations',
  POS: 'Wallets',
  CHG: 'Wallets',
  WHALES: 'Wallets',
  WALLET: 'Wallets',
  HLP: 'Cohorts',
  SMART: 'Cohorts',
  NEWS: 'News and social',
  XFEED: 'News and social',
  POLY: 'News and social',
  ALERTS: 'System',
};

export interface CatalogEntry {
  kind: PanelKind;
  mnemonic: string;
  title: string;
  description: string;
  group: Group;
  coin: boolean;
}

export function catalogEntries(kinds: readonly PanelKind[] = PANEL_KINDS): CatalogEntry[] {
  return kinds.map((kind) => {
    const def: { mnemonic: string; title: string; symbolScoped: boolean; description?: unknown } =
      panelDef(kind);
    return {
      kind,
      mnemonic: def.mnemonic,
      title: def.title,
      description: typeof def.description === 'string' ? def.description : def.title,
      group: GROUP_OF[kind] ?? 'Market',
      coin: def.symbolScoped,
    };
  });
}

/** Entries matching every word of `query`, grouped in GROUPS order, mnemonic matches first. */
export function searchCatalog(
  entries: readonly CatalogEntry[],
  query: string,
): { group: Group; entries: CatalogEntry[] }[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const rank = (e: CatalogEntry) =>
    words.length > 0 && e.mnemonic.toLowerCase().startsWith(words[0]!) ? 0 : 1;
  const hits = entries.filter((e) => {
    const text = `${e.mnemonic} ${e.title} ${e.description} ${e.group}`.toLowerCase();
    return words.every((w) => text.includes(w));
  });
  return GROUPS.map((group) => ({
    group,
    entries: hits.filter((e) => e.group === group).sort((a, b) => rank(a) - rank(b)),
  })).filter((g) => g.entries.length > 0);
}

/** Index in `flat` to highlight for `query`: an exact mnemonic, then a mnemonic prefix, then the first. */
export function bestMatch(flat: readonly CatalogEntry[], query: string): number {
  const q = query.trim().toLowerCase();
  if (q === '') return 0;
  const exact = flat.findIndex((e) => e.mnemonic.toLowerCase() === q);
  if (exact !== -1) return exact;
  return Math.max(
    0,
    flat.findIndex((e) => e.mnemonic.toLowerCase().startsWith(q)),
  );
}
