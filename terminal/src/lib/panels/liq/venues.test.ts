import { describe, expect, it } from 'vitest';
import { downNote, nameList, venueFeeds } from './venues';

const LIMITS: Record<string, number> = {
  hyperliquid_whales: 300_000,
  hyperliquid_trades: 60_000,
  polymarket: 300_000,
};
const feed = (name: string, connected: boolean, last: number | null) => ({
  name,
  connected,
  last_message: last,
  messages: 1,
  reconnects: 0,
  errors: 0,
  silent_after_ms: LIMITS[name] ?? null,
  core: true,
});

describe('liquidation venue feeds', () => {
  const now = 1_000_000;
  const feeds = [
    feed('hyperliquid_whales', true, now - 2_000),
    feed('binance_liquidations', false, now - 600_000),
    feed('bybit_liquidations', true, now - 45_000),
    feed('polymarket', true, now),
  ];

  it('maps each venue to its feed, with a last print only where messages are prints', () => {
    expect(venueFeeds(feeds, now)).toEqual([
      { venue: 'hyperliquid', label: 'Hyperliquid', short: 'HL', state: 'ok', lastPrint: null },
      { venue: 'binance', label: 'Binance', short: 'BIN', state: 'down', lastPrint: now - 600_000 },
      { venue: 'bybit', label: 'Bybit', short: 'BYB', state: 'ok', lastPrint: now - 45_000 },
      { venue: 'okx', label: 'OKX', short: 'OKX', state: 'unknown', lastPrint: null },
    ]);
  });

  it('claims nothing while health is unknown', () => {
    expect(venueFeeds(null, now).map((v) => v.state)).toEqual([
      'unknown',
      'unknown',
      'unknown',
      'unknown',
    ]);
    expect(downNote(venueFeeds(null, now))).toBeNull();
  });

  it('names the down feeds in prose', () => {
    expect(downNote(venueFeeds(feeds, now))).toBe('The Binance feed is down.');
    const three = [
      feed('binance_liquidations', false, null),
      feed('bybit_liquidations', false, null),
      feed('okx_liquidations', false, null),
    ];
    expect(downNote(venueFeeds(three, now))).toBe('Binance, Bybit and OKX feeds are down.');
  });

  it('joins names with a final and', () => {
    expect(nameList([])).toBe('');
    expect(nameList(['Hyperliquid'])).toBe('Hyperliquid');
    expect(nameList(['A', 'B'])).toBe('A and B');
  });
});
