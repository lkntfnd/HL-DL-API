import { kindForMnemonic, panelDef, type PanelKind } from '../panels/registry';
import type { SplitDir } from '../state/layout';
import { templateFromWord, type NewTemplate } from '../state/manage';
import { isCoin, LINK_COLORS, type LinkColor, normalizeCoin } from '../state/links';

export type Command =
  | { type: 'function'; kind: PanelKind; symbol: string | null }
  | { type: 'symbol'; symbol: string }
  | { type: 'help' }
  | { type: 'layout'; name: string }
  | { type: 'link'; color: LinkColor | null }
  | { type: 'wallet'; address: string }
  | { type: 'split'; dir: SplitDir }
  | { type: 'close' }
  | { type: 'new'; template: NewTemplate }
  | { type: 'settings' }
  | { type: 'add'; kind: PanelKind }
  | { type: 'catalog'; query: string }
  | { type: 'rename'; name: string }
  | { type: 'close-workspace' }
  | { type: 'undo' }
  | { type: 'export'; all: boolean }
  | { type: 'import' }
  | { type: 'alert'; coin: string; price: number; note: string | null }
  | { type: 'key' }
  | { type: 'logout' };

export const TYPED_IN_FULL: ReadonlySet<Command['type']> = new Set(['logout', 'close-workspace']);

export type ParseResult = { ok: true; command: Command } | { ok: false; error: string };

export interface ParseContext {
  coins: ReadonlyMap<string, string> | null;
}

export const KEYWORDS = {
  HELP: 'List functions and keys',
  LAYOUT: 'Switch workspace: LAYOUT <name>',
  LINK: 'Link group of the focused panel: LINK AMBER|CYAN|MAGENTA|LIME|NONE',
  WALLET: 'Inspect a wallet: WALLET 0x...',
  SPLIT: 'Split the focused panel: SPLIT H (right) or SPLIT V (below)',
  CLOSE: 'Close the focused panel; CLOSE WS closes the workspace',
  NEW: 'New workspace: NEW <preset>, NEW BLANK or NEW CUSTOM (empty)',
  ADD: 'Add a panel to the workspace: ADD <function>, or ADD alone for the list',
  SETTINGS: 'Themes, notifications, keys, workspaces and account',
  RENAME: 'Rename the workspace: RENAME <name>',
  UNDO: 'Reopen the workspace closed in the last 10 seconds',
  EXPORT: 'Download the workspace as JSON; EXPORT ALL for every workspace',
  IMPORT: 'Add workspaces from an exported JSON file',
  ALERT: 'Price alert: <COIN> ALERT <price> [note], for example BTC ALERT 45000 breakout',
  KEY: 'Enter a different API key',
  LOGOUT: 'Forget the API key on this device',
} as const;

export type Keyword = keyof typeof KEYWORDS;

const ADDRESS = /^0x[0-9a-fA-F]{40}$/;

export function tokenize(input: string): string[] {
  return input.trim().split(/\s+/).filter(Boolean);
}

export function coinIndex(coins: Iterable<string>): Map<string, string> {
  const index = new Map<string, string>();
  for (const coin of coins) index.set(coin.toLowerCase(), coin);
  return index;
}

export function resolveCoin(token: string, ctx: ParseContext): string | null {
  if (!isCoin(token)) return null;
  if (ctx.coins === null || ctx.coins.size === 0) return normalizeCoin(token);
  return ctx.coins.get(token.toLowerCase()) ?? null;
}

export function listedCoin(token: string, ctx: ParseContext): string | null {
  return ctx.coins?.get(token.toLowerCase()) ?? null;
}

export function linkFromWord(word: string): LinkColor | null | undefined {
  const upper = word.toUpperCase();
  if (upper === 'NONE' || upper === 'OFF') return null;
  return LINK_COLORS.find((c) => c.toUpperCase() === upper || c[0]!.toUpperCase() === upper);
}

const fail = (error: string): ParseResult => ({ ok: false, error });
const ok = (command: Command): ParseResult => ({ ok: true, command });

function parseKeyword(word: Keyword, rest: string[]): ParseResult {
  const [arg, ...extra] = rest;
  const noArgs = (command: Command) =>
    rest.length === 0 ? ok(command) : fail(`${word} takes no arguments.`);
  switch (word) {
    case 'HELP':
      return noArgs({ type: 'help' });
    case 'CLOSE': {
      const target = arg?.toUpperCase();
      if (arg === undefined) return ok({ type: 'close' });
      if (extra.length === 0 && (target === 'WS' || target === 'WORKSPACE')) {
        return ok({ type: 'close-workspace' });
      }
      return fail('Use CLOSE for the panel or CLOSE WS for the workspace.');
    }
    case 'UNDO':
      return noArgs({ type: 'undo' });
    case 'IMPORT':
      return noArgs({ type: 'import' });
    case 'EXPORT': {
      if (arg === undefined) return ok({ type: 'export', all: false });
      if (extra.length === 0 && arg.toUpperCase() === 'ALL')
        return ok({ type: 'export', all: true });
      return fail('Use EXPORT for this workspace or EXPORT ALL.');
    }
    case 'NEW': {
      if (arg === undefined) return ok({ type: 'new', template: 'blank' });
      const template = extra.length === 0 ? templateFromWord(arg) : undefined;
      return template === undefined
        ? fail(
            'Use NEW BLANK, NEW CUSTOM or NEW with a preset: Overview, Liquidations, Whales or Scalper.',
          )
        : ok({ type: 'new', template });
    }
    case 'ADD': {
      const kind = arg !== undefined && extra.length === 0 ? kindForMnemonic(arg) : null;
      return ok(kind ? { type: 'add', kind } : { type: 'catalog', query: rest.join(' ') });
    }
    case 'SETTINGS':
      return noArgs({ type: 'settings' });
    case 'RENAME':
      return rest.length === 0
        ? fail('Name the workspace: RENAME <name>.')
        : ok({ type: 'rename', name: rest.join(' ') });
    case 'ALERT':
      return fail('Start with the coin: BTC ALERT 45000 [note].');
    case 'KEY':
      return noArgs({ type: 'key' });
    case 'LOGOUT':
      return noArgs({ type: 'logout' });
    case 'LAYOUT':
      return rest.length === 0
        ? fail('Name a workspace: LAYOUT <name>.')
        : ok({ type: 'layout', name: rest.join(' ') });
    case 'LINK': {
      if (arg === undefined || extra.length > 0)
        return fail('Use LINK AMBER, CYAN, MAGENTA, LIME or NONE.');
      const color = linkFromWord(arg);
      return color === undefined
        ? fail(`${arg} is not a link colour. Use AMBER, CYAN, MAGENTA, LIME or NONE.`)
        : ok({ type: 'link', color });
    }
    case 'SPLIT': {
      const dir = arg?.toUpperCase();
      if (extra.length > 0 || (dir !== 'H' && dir !== 'V')) {
        return fail('Use SPLIT H for a panel to the right or SPLIT V for one below.');
      }
      return ok({ type: 'split', dir: dir === 'H' ? 'row' : 'col' });
    }
    case 'WALLET':
      if (arg === undefined) return ok({ type: 'function', kind: 'WALLET', symbol: null });
      if (extra.length > 0 || !ADDRESS.test(arg)) {
        return fail('A wallet address is 0x followed by 40 hex characters.');
      }
      return ok({ type: 'wallet', address: arg.toLowerCase() });
  }
}

function functionCommand(
  kind: PanelKind,
  symbol: string | null,
  extra: string[],
  ctx: ParseContext,
): ParseResult {
  const def = panelDef(kind);
  if (symbol !== null && !def.symbolScoped) {
    return fail(`${def.mnemonic} shows every coin; type ${def.mnemonic} without ${symbol}.`);
  }
  if (extra.length > 0) {
    const coin = symbol === null && extra.length === 1 ? resolveCoin(extra[0]!, ctx) : null;
    if (coin !== null && def.symbolScoped)
      return fail(`Put the coin first: ${coin} ${def.mnemonic}.`);
    const typed = symbol === null ? def.mnemonic : `${symbol} ${def.mnemonic}`;
    return fail(`${typed} takes nothing after it; remove ${extra.join(' ')}.`);
  }
  return ok({ type: 'function', kind, symbol });
}

const PRICE = /^(\d+\.?\d*|\.\d+)$/;
const NOTE_MAX = 80;

function parseAlert(token: string, rest: string[], ctx: ParseContext): ParseResult {
  const coin = resolveCoin(token, ctx);
  if (coin === null) return fail(`${token} is not a known coin. Type HELP for the list.`);
  const [priceToken, ...words] = rest;
  if (priceToken === undefined) return fail(`Give a price: ${coin} ALERT 45000 [note].`);
  const price = PRICE.test(priceToken.replaceAll(',', ''))
    ? Number(priceToken.replaceAll(',', ''))
    : NaN;
  if (!Number.isFinite(price) || price <= 0) {
    return fail(`${priceToken} is not a price. Use a number above zero: ${coin} ALERT 45000.`);
  }
  const note = words.join(' ');
  if (note.length > NOTE_MAX) return fail(`The note can be at most ${NOTE_MAX} characters.`);
  return ok({ type: 'alert', coin, price, note: note === '' ? null : note });
}

export function parseCommand(input: string, ctx: ParseContext): ParseResult {
  const tokens = tokenize(input);
  const [first, second, ...rest] = tokens;
  if (first === undefined) return fail('Type a coin, a function or HELP.');
  const secondKind = second === undefined ? null : kindForMnemonic(second);
  const listed = listedCoin(first, ctx);
  if (listed !== null && secondKind) return functionCommand(secondKind, listed, rest, ctx);
  const upper = first.toUpperCase();
  if (second?.toUpperCase() === 'ALERT' && upper !== 'ALERT') return parseAlert(first, rest, ctx);
  if (Object.hasOwn(KEYWORDS, upper)) {
    return parseKeyword(upper as Keyword, tokens.slice(1));
  }
  const kind = kindForMnemonic(first);
  if (kind) return functionCommand(kind, null, tokens.slice(1), ctx);
  const symbol = resolveCoin(first, ctx);
  if (symbol === null) {
    return fail(`${first} is not a known coin or function. Type HELP for the list.`);
  }
  if (second === undefined) return ok({ type: 'symbol', symbol });
  if (!secondKind) return fail(`${second} is not a function. Type HELP for the list.`);
  return functionCommand(secondKind, symbol, rest, ctx);
}
