import { describe, expect, it } from 'vitest';
import { complete, enterAction, matchScore } from './complete';
import { coinIndex, parseCommand, tokenize } from './parse';

const coins = ['BTC', 'ETH', 'SOL', 'kPEPE', 'xyz:TSLA', 'BLUR', 'LINK', 'NEAR'];
const ctx = { coins: coinIndex(coins) };
const noUniverse = { coins: null };

describe('tokenize', () => {
  it('splits on any whitespace and drops empties', () => {
    expect(tokenize('  btc \t liq  ')).toEqual(['btc', 'liq']);
    expect(tokenize('   ')).toEqual([]);
  });
});

describe('parseCommand', () => {
  it.each([
    ['BTC LIQ', { type: 'function', kind: 'LIQ', symbol: 'BTC' }],
    ['btc liq', { type: 'function', kind: 'LIQ', symbol: 'BTC' }],
    ['XYZ:tsla CHART', { type: 'function', kind: 'CHART', symbol: 'xyz:TSLA' }],
    ['WATCH', { type: 'function', kind: 'WATCH', symbol: null }],
    ['whales', { type: 'function', kind: 'WHALES', symbol: null }],
    ['eth', { type: 'symbol', symbol: 'ETH' }],
    ['HELP', { type: 'help' }],
    ['layout My Desk', { type: 'layout', name: 'My Desk' }],
    ['LINK cyan', { type: 'link', color: 'cyan' }],
    ['LINK m', { type: 'link', color: 'magenta' }],
    ['LINK none', { type: 'link', color: null }],
    ['SPLIT H', { type: 'split', dir: 'row' }],
    ['split v', { type: 'split', dir: 'col' }],
    ['CLOSE', { type: 'close' }],
    ['close ws', { type: 'close-workspace' }],
    ['CLOSE WORKSPACE', { type: 'close-workspace' }],
    ['NEW', { type: 'new', template: 'blank' }],
    ['new blank', { type: 'new', template: 'blank' }],
    ['new custom', { type: 'new', template: 'custom' }],
    ['new whales', { type: 'new', template: 'whales' }],
    ['SETTINGS', { type: 'settings' }],
    ['add liq', { type: 'add', kind: 'LIQ' }],
    ['ADD', { type: 'catalog', query: '' }],
    ['ADD order book', { type: 'catalog', query: 'order book' }],
    ['RENAME  My   Desk ', { type: 'rename', name: 'My Desk' }],
    ['UNDO', { type: 'undo' }],
    ['EXPORT', { type: 'export', all: false }],
    ['export all', { type: 'export', all: true }],
    ['IMPORT', { type: 'import' }],
    ['KEY', { type: 'key' }],
    ['LOGOUT', { type: 'logout' }],
    [
      'WALLET 0xABCDEF0123456789abcdef0123456789ABCDEF01',
      { type: 'wallet', address: '0xabcdef0123456789abcdef0123456789abcdef01' },
    ],
    ['WALLET', { type: 'function', kind: 'WALLET', symbol: null }],
    ['LINK LIQ', { type: 'function', kind: 'LIQ', symbol: 'LINK' }],
    ['near chart', { type: 'function', kind: 'CHART', symbol: 'NEAR' }],
    ['NEAR', { type: 'function', kind: 'NEAR', symbol: null }],
    ['LINK lime', { type: 'link', color: 'lime' }],
    ['BTC ALERT 45000', { type: 'alert', coin: 'BTC', price: 45_000, note: null }],
    ['btc alert 45000 breakout', { type: 'alert', coin: 'BTC', price: 45_000, note: 'breakout' }],
    [
      'eth Alert 2,400.5 retest of the  range',
      { type: 'alert', coin: 'ETH', price: 2_400.5, note: 'retest of the range' },
    ],
    ['LINK ALERT .25', { type: 'alert', coin: 'LINK', price: 0.25, note: null }],
  ])('%s', (input, command) => {
    expect(parseCommand(input, ctx)).toEqual({ ok: true, command });
  });

  it.each([
    ['', 'Type a coin, a function or HELP.'],
    ['DOGE LIQ', 'DOGE is not a known coin or function. Type HELP for the list.'],
    ['BTC NOPE', 'NOPE is not a function. Type HELP for the list.'],
    ['BTC WATCH', 'WATCH shows every coin; type WATCH without BTC.'],
    ['SPLIT X', 'Use SPLIT H for a panel to the right or SPLIT V for one below.'],
    ['LINK teal', 'teal is not a link colour. Use AMBER, CYAN, MAGENTA, LIME or NONE.'],
    ['WALLET 0x123', 'A wallet address is 0x followed by 40 hex characters.'],
    ['CLOSE now', 'Use CLOSE for the panel or CLOSE WS for the workspace.'],
    [
      'NEW nope',
      'Use NEW BLANK, NEW CUSTOM or NEW with a preset: Overview, Liquidations, Whales or Scalper.',
    ],
    ['SETTINGS now', 'SETTINGS takes no arguments.'],
    ['RENAME', 'Name the workspace: RENAME <name>.'],
    ['EXPORT some', 'Use EXPORT for this workspace or EXPORT ALL.'],
    ['IMPORT now', 'IMPORT takes no arguments.'],
    ['LAYOUT', 'Name a workspace: LAYOUT <name>.'],
    ['BTC-PERP', 'BTC-PERP is not a known coin or function. Type HELP for the list.'],
    ['FOO', 'FOO is not a known coin or function. Type HELP for the list.'],
    ['log', 'log is not a known coin or function. Type HELP for the list.'],
    ['LIQ BTC', 'Put the coin first: BTC LIQ.'],
    ['ETH LIQ X', 'ETH LIQ takes nothing after it; remove X.'],
    ['WATCH now', 'WATCH takes nothing after it; remove now.'],
    ['LINK', 'Use LINK AMBER, CYAN, MAGENTA, LIME or NONE.'],
    ['BTC ALERT', 'Give a price: BTC ALERT 45000 [note].'],
    ['BTC ALERT abc', 'abc is not a price. Use a number above zero: BTC ALERT 45000.'],
    ['BTC ALERT 0', '0 is not a price. Use a number above zero: BTC ALERT 45000.'],
    ['BTC ALERT -5', '-5 is not a price. Use a number above zero: BTC ALERT 45000.'],
    ['BTC ALERT 1e5', '1e5 is not a price. Use a number above zero: BTC ALERT 45000.'],
    ['ALERT', 'Start with the coin: BTC ALERT 45000 [note].'],
    ['ALERT 45000', 'Start with the coin: BTC ALERT 45000 [note].'],
    ['DOGE ALERT 1', 'DOGE is not a known coin. Type HELP for the list.'],
    [`BTC ALERT 1 ${'x'.repeat(81)}`, 'The note can be at most 80 characters.'],
  ])('rejects %j', (input, error) => {
    expect(parseCommand(input, ctx)).toEqual({ ok: false, error });
  });

  it('keeps keyword meaning for a keyword-shaped coin before the universe has loaded', () => {
    expect(parseCommand('LINK LIQ', noUniverse)).toEqual({
      ok: false,
      error: 'LIQ is not a link colour. Use AMBER, CYAN, MAGENTA, LIME or NONE.',
    });
  });

  it('accepts any well-formed coin before the universe has loaded', () => {
    expect(parseCommand('doge liq', noUniverse)).toEqual({
      ok: true,
      command: { type: 'function', kind: 'LIQ', symbol: 'DOGE' },
    });
  });
});

describe('matchScore', () => {
  it('ranks exact, then prefix, then subsequence matches', () => {
    expect([
      matchScore('liq', 'LIQ'),
      matchScore('li', 'LIQ'),
      matchScore('lq', 'LIQ'),
      matchScore('qx', 'LIQ'),
    ]).toEqual([0, 1, 2, null]);
  });
});

describe('complete', () => {
  const full = { ...ctx, coinList: coins, layouts: ['Overview', 'Whales'] };
  const labels = (input: string) => complete(input, full).map((c) => c.label);

  it('offers functions, keywords and coins for the first word', () => {
    expect(labels('BL')).toEqual(['BLUR']);
    expect(labels('he')).toEqual(['HELP', 'WHALES']);
    expect(labels('wh')).toEqual(['WHALES', 'WATCH']);
  });

  it('offers only coin-scoped functions after a coin', () => {
    expect(labels('BTC ')).toEqual([
      'LIQ',
      'CHART',
      'LMAP',
      'POS',
      'CHG',
      'WHALES',
      'FLOW',
      'BOOK',
    ]);
    expect(labels('eth l')).toEqual(['LIQ', 'LMAP', 'FLOW', 'ALERT', 'WHALES']);
    expect(labels('btc ale')).toEqual(['ALERT', 'WHALES']);
  });

  it('completes keyword arguments', () => {
    expect(labels('LINK ')).toEqual([
      'AMBER',
      'CYAN',
      'MAGENTA',
      'LIME',
      'NONE',
      'LIQ',
      'CHART',
      'LMAP',
    ]);
    expect(labels('split ')).toEqual(['H', 'V']);
    expect(labels('LAYOUT wh')).toEqual(['Whales']);
    expect(labels('NEW ')).toEqual([
      'BLANK',
      'CUSTOM',
      'Overview',
      'Liquidations',
      'Whales',
      'Scalper',
      'News',
    ]);
    expect(labels('new sc')).toEqual(['Scalper']);
    expect(labels('CLOSE ')).toEqual(['WS']);
    expect(labels('export ')).toEqual(['ALL']);
  });

  it('builds the full input for the chosen completion', () => {
    expect(complete('btc li', full)[0]).toEqual({
      kind: 'function',
      value: 'btc LIQ ',
      label: 'LIQ',
      detail: 'Liquidation tape',
    });
  });

  it('lists a coin that shares a keyword or function name once per kind', () => {
    const keyed = (input: string) => complete(input, full).map((c) => `${c.kind}:${c.label}`);
    expect(keyed('link')).toEqual(['keyword:LINK', 'coin:LINK']);
    expect(keyed('near')).toEqual(['function:NEAR', 'coin:NEAR']);
    expect(keyed('LINK li')).toEqual(['function:LIQ', 'argument:LIME']);
    expect(keyed('NEAR ch')).toEqual(['function:CHG', 'function:CHART']);
  });

  it('offers nothing for an empty line', () => {
    expect(complete('', full)).toEqual([]);
  });
});

describe('enterAction', () => {
  const full = { ...ctx, coinList: coins, layouts: ['Overview', 'Liquidations'] };
  const press = (input: string, active = -1) =>
    enterAction(input, complete(input, full), active, ctx);

  it('runs the typed input as is when no completion is highlighted', () => {
    expect(press('eth li')).toEqual({ run: 'eth li' });
    expect(press('FOO')).toEqual({ run: 'FOO' });
    expect(press('BTC LIQ')).toEqual({ run: 'BTC LIQ' });
  });

  it('runs the completion the user moved to', () => {
    expect(press('eth l', 1)).toEqual({ run: 'eth LMAP ' });
  });

  it('only fills a highlighted destructive command', () => {
    expect(press('log', 0)).toEqual({ fill: 'LOGOUT ' });
    expect(press('close w', 0)).toEqual({ fill: 'close WS ' });
    expect(press('LOGOUT')).toEqual({ run: 'LOGOUT' });
  });
});
