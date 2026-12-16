import { describe, expect, it } from 'vitest';
import { passesTrade, tradeIdentities, tradeKey, type TradeOut } from './trades';

const trade: TradeOut = {
  coin: 'BTC',
  side: 'buy',
  px: 100_000,
  sz: 1.5,
  notional: 150_000,
  time: 1,
  tid: 42,
  buyer: '0xB',
  seller: '0xs',
  buyer_label: 'Desk One',
  buyer_tags: ['whale', 'smart'],
  seller_label: null,
  seller_tags: [],
};

describe('whale trades', () => {
  it('keys a trade by coin and trade id so both stores dedupe', () => {
    expect(tradeKey(trade)).toBe('BTC|42');
  });

  it('learns buyer and seller identities, skipping missing addresses', () => {
    const { buyer: _b, seller: _s, ...anonymous } = trade;
    expect(tradeIdentities([trade, { ...anonymous, tid: 43 }])).toEqual([
      ['0xB', { label: 'Desk One', tags: ['whale', 'smart'] }],
      ['0xs', { label: null, tags: [] }],
    ]);
  });

  it('filters by minimum notional and coin', () => {
    expect(passesTrade(trade, { minUsd: 100_000, coin: null })).toBe(true);
    expect(passesTrade(trade, { minUsd: 250_000, coin: null })).toBe(false);
    expect(passesTrade(trade, { minUsd: 0, coin: 'ETH' })).toBe(false);
  });
});
