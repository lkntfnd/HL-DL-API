import { describe, expect, it } from 'vitest';
import { changeKey, describeChange, passes, type PositionChange } from './changes';

function change(
  kind: PositionChange['kind'],
  before: number,
  after: number,
  usd = 100_000,
): PositionChange {
  return {
    address: '0xa',
    coin: 'ETH',
    kind,
    size_before: before,
    size_after: after,
    delta_usd: usd,
    px: 4_000,
    time: 1_765_890_000_000,
  };
}

describe('describeChange', () => {
  it.each([
    ['opened', 0, 10, 'OPENED', 'LONG', 10, 'up'],
    ['opened', 0, -5, 'OPENED', 'SHORT', -5, 'down'],
    ['increased', -5, -8, 'INCREASED', 'SHORT', -3, 'down'],
    ['reduced', 10, 4, 'REDUCED', 'LONG', -6, 'down'],
    ['reduced', -10, -4, 'REDUCED', 'SHORT', 6, 'up'],
    ['flipped', 10, -2, 'FLIPPED', 'SHORT', -12, 'down'],
    ['closed', -100, 0, 'CLOSED', 'SHORT', 100, 'up'],
  ] as const)('%s %s -> %s: %s %s, delta %s', (kind, before, after, word, side, delta, tone) => {
    expect(describeChange(change(kind, before, after))).toEqual({ word, side, delta, tone });
  });
});

describe('change filter', () => {
  const all = {
    kinds: ['opened', 'increased', 'reduced', 'flipped', 'closed'] as const,
    minUsd: 0,
    tags: [] as const,
    coin: null,
  };
  const smart = { label: null, tags: ['smart'] as const };
  const plain = { label: null, tags: [] as const };

  it('applies kind, minimum USD, coin and tag', () => {
    const c = change('closed', -100, 0, 400_000);
    expect(passes(c, plain, all)).toBe(true);
    expect(passes(c, plain, { ...all, kinds: ['opened'] })).toBe(false);
    expect(passes(c, plain, { ...all, minUsd: 500_000 })).toBe(false);
    expect(passes(c, plain, { ...all, coin: 'BTC' })).toBe(false);
    expect(passes(c, plain, { ...all, tags: ['smart', 'dumb'] })).toBe(false);
    expect(passes(c, smart, { ...all, tags: ['smart', 'dumb'] })).toBe(true);
  });

  it('keys a change by wallet, coin, time, kind and resulting size', () => {
    expect(changeKey(change('closed', -100, 0))).toBe('0xa|ETH|1765890000000|closed|0');
  });
});
