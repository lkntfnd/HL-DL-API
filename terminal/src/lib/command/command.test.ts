import { describe, expect, it } from 'vitest';
import { complete, inputForEnter, matchScore } from './complete';
import { coinIndex, parseCommand, tokenize } from './parse';

const coins = ['BTC', 'ETH', 'SOL', 'kPEPE', 'xyz:TSLA', 'BLUR'];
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
    ['BTC LIQ', { type: 'function', kind: 'LIQ', symbol: 'BTC', args: [] }],
    ['btc liq', { type: 'function', kind: 'LIQ', symbol: 'BTC', args: [] }],
    ['kpepe chart 1h', { type: 'function', kind: 'CHART', symbol: 'kPEPE', args: ['1h'] }],
    ['XYZ:tsla CHART', { type: 'function', kind: 'CHART', symbol: 'xyz:TSLA', args: [] }],
    ['WATCH', { type: 'function', kind: 'WATCH', symbol: null, args: [] }],
    ['whales', { type: 'function', kind: 'WHALES', symbol: null, args: [] }],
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
    ['WALLET', { type: 'function', kind: 'WALLET', symbol: null, args: [] }],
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
  ])('rejects %j', (input, error) => {
    expect(parseCommand(input, ctx)).toEqual({ ok: false, error });
  });

  it('accepts any well-formed coin before the universe has loaded', () => {
    expect(parseCommand('doge liq', noUniverse)).toEqual({
      ok: true,
      command: { type: 'function', kind: 'LIQ', symbol: 'DOGE', args: [] },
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
    expect(labels('eth l')).toEqual(['LIQ', 'LMAP', 'FLOW', 'WHALES']);
  });

  it('completes keyword arguments', () => {
    expect(labels('LINK ')).toEqual(['AMBER', 'CYAN', 'MAGENTA', 'LIME', 'NONE']);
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
      value: 'btc LIQ ',
      label: 'LIQ',
      detail: 'Liquidation tape',
    });
  });

  it('offers nothing for an empty line', () => {
    expect(complete('', full)).toEqual([]);
  });
});

describe('inputForEnter', () => {
  const full = { ...ctx, coinList: coins, layouts: ['Overview', 'Liquidations'] };
  const run = (input: string, active = -1) => inputForEnter(input, complete(input, full), active);

  it('completes a partial last word to the top completion', () => {
    expect(run('eth li')).toBe('eth LIQ ');
    expect(run('layout liq')).toBe('layout Liquidations ');
  });

  it('keeps the typed input when its last word is already exact', () => {
    expect(run('btc')).toBe('btc');
    expect(run('BTC LIQ')).toBe('BTC LIQ');
    expect(run('split h ')).toBe('split h ');
  });

  it('uses the completion the user moved to', () => {
    expect(run('eth l', 1)).toBe('eth LMAP ');
  });

  it('leaves input without completions alone', () => {
    expect(run('qqqq')).toBe('qqqq');
  });
});
