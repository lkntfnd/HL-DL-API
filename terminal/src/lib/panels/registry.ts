import type { PanelDef, Settings } from './define';
import alerts from './alerts/def';
import book from './book/def';
import chart from './chart/def';
import chg from './chg/def';
import flow from './flow/def';
import fund from './fund/def';
import hlp from './hlp/def';
import liq from './liq/def';
import lmap from './lmap/def';
import lstat from './lstat/def';
import movers from './movers/def';
import near from './near/def';
import news from './news/def';
import oi from './oi/def';
import poly from './poly/def';
import pos from './pos/def';
import smart from './smart/def';
import vprof from './vprof/def';
import wallet from './wallet/def';
import watch from './watch/def';
import whales from './whales/def';
import xfeed from './xfeed/def';

export const registry = {
  WATCH: watch,
  LIQ: liq,
  CHART: chart,
  LMAP: lmap,
  POS: pos,
  CHG: chg,
  WHALES: whales,
  NEAR: near,
  LSTAT: lstat,
  FLOW: flow,
  BOOK: book,
  OI: oi,
  FUND: fund,
  MOVERS: movers,
  HLP: hlp,
  SMART: smart,
  WALLET: wallet,
  POLY: poly,
  ALERTS: alerts,
  VPROF: vprof,
  NEWS: news,
  XFEED: xfeed,
} as const;

type Registry = typeof registry;
export type PanelKind = keyof Registry;
export type SettingsOf<K extends PanelKind> =
  Registry[K] extends PanelDef<K, infer S extends Settings> ? S : never;

export const PANEL_KINDS = Object.keys(registry) as PanelKind[];

export function isPanelKind(value: unknown): value is PanelKind {
  return typeof value === 'string' && Object.hasOwn(registry, value);
}

export function panelDef<K extends PanelKind>(kind: K): Registry[K] {
  return registry[kind];
}

const byMnemonic = new Map<string, PanelKind>(
  PANEL_KINDS.map((kind) => [registry[kind].mnemonic.toUpperCase(), kind]),
);

export function kindForMnemonic(word: string): PanelKind | null {
  return byMnemonic.get(word.toUpperCase()) ?? null;
}

export function checkRegistry(): string[] {
  const problems: string[] = [];
  for (const kind of PANEL_KINDS) {
    const def: { kind: string; description?: string } = registry[kind];
    if (def.kind !== kind) problems.push(`${kind} is registered under the wrong key`);
    if (!def.description?.trim()) problems.push(`${kind} has no description`);
  }
  if (byMnemonic.size !== PANEL_KINDS.length) problems.push('two panels share a mnemonic');
  return problems;
}
