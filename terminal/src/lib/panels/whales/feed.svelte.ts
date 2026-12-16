import { get } from '../../api/client';
import { LiveFeed } from '../_positions/feed.svelte';
import { tradeIdentities, tradeKey, type Trade } from './trades';

const BACKFILL_LIMIT = 500;

// Whale and large trades use separate thresholds; the union of both stores covers either order.
export const whaleFeed = new LiveFeed({
  events: ['whale_trade', 'large_trade'] as const,
  fromStream: (_name, trade: Trade) => trade,
  backfill: async (signal) => {
    const query = { limit: BACKFILL_LIMIT };
    const [whales, large] = await Promise.all([
      get('/api/whales.json', { query }, { signal }),
      get('/api/large_trades.json', { query }, { signal }),
    ]);
    const events = [...whales.data, ...large.data];
    return { events, identities: tradeIdentities(events) };
  },
  key: tradeKey,
  time: (t) => t.time,
  capacity: 1000,
  refreshMs: 60_000,
  what: 'whale trade history',
});
