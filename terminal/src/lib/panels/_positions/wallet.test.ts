import { describe, expect, it } from 'vitest';
import {
  addressProblem,
  badges,
  describeWallet,
  learnIdentities,
  parseAddress,
  shortAddress,
} from './wallet';

const ADDR = '0x0123456789ABCDEF0123456789abcdef01234567';

describe('address validation', () => {
  it('accepts 0x plus 40 hex characters, trimmed and lower-cased', () => {
    expect(parseAddress(`  ${ADDR} `)).toBe('0x0123456789abcdef0123456789abcdef01234567');
    expect(parseAddress('0x123')).toBeNull();
    expect(parseAddress(`${ADDR}0`)).toBeNull();
    expect(parseAddress('0x0123456789abcdef0123456789abcdef0123456g')).toBeNull();
  });

  it.each([
    ['', 'Enter a wallet address.'],
    ['   ', 'Enter a wallet address.'],
    ['1234', 'A wallet address starts with 0x.'],
    ['0xzz', 'Only the characters 0-9 and a-f may follow 0x.'],
    ['0x1234', 'An address has 40 hex characters after 0x; this one has 4.'],
    [ADDR, null],
  ])('%j -> %j', (input, problem) => {
    expect(addressProblem(input)).toBe(problem);
  });
});

describe('wallet display', () => {
  it('shortens to the first four and last four hex characters', () => {
    expect(shortAddress('0x0123456789abcdef0123456789abcdef01234567')).toBe('0x0123…4567');
    expect(shortAddress('0x12')).toBe('0x12');
  });

  it('orders badges and leaves out the whale tag', () => {
    expect(badges(['whale', 'watchlist', 'smart', 'hlp']).map((b) => b.text)).toEqual([
      'SMART',
      'HLP',
      'WATCH',
    ]);
    expect(badges(['whale'])).toEqual([]);
  });

  it('names the label and tags after the full address', () => {
    expect(describeWallet('0xab', { label: 'Desk One', tags: ['dumb'] })).toBe(
      '0xab, Desk One, Bottom of the leaderboard',
    );
    expect(describeWallet('0xab', { label: null, tags: [] })).toBe('0xab');
  });

  it('learns identities by lower-cased address, newest wins', () => {
    const first = learnIdentities(new Map(), [['0xAB', { label: 'A', tags: [] }]]);
    const second = learnIdentities(first, [['0xab', { label: 'B', tags: ['smart'] }]]);
    expect([...second.entries()]).toEqual([['0xab', { label: 'B', tags: ['smart'] }]]);
    expect(first.get('0xab')).toEqual({ label: 'A', tags: [] });
  });
});
