import type { components } from '../../api/schema';
import { feedState, type FeedState } from '../../shell/health';
import { VENUES, type Venue } from './def';

type Feed = components['schemas']['PublicFeed'];

// Hyperliquid liquidations come from the whale poller, whose messages are polls, not prints.
const FEED_OF: Record<Venue, { name: string; printsOnly: boolean }> = {
  hyperliquid: { name: 'hyperliquid_whales', printsOnly: false },
  binance: { name: 'binance_liquidations', printsOnly: true },
  bybit: { name: 'bybit_liquidations', printsOnly: true },
  okx: { name: 'okx_liquidations', printsOnly: true },
};

export interface VenueFeed {
  venue: Venue;
  label: string;
  short: string;
  state: FeedState | 'unknown';
  lastPrint: number | null;
}

export function venueFeeds(feeds: readonly Feed[] | null, now: number): VenueFeed[] {
  return VENUES.map((v) => {
    const source = FEED_OF[v.value];
    const feed = feeds?.find((f) => f.name === source.name);
    return {
      venue: v.value,
      label: v.label,
      short: v.short,
      state: feed ? feedState(feed, now) : 'unknown',
      lastPrint: feed && source.printsOnly ? feed.last_message : null,
    };
  });
}

export function nameList(names: readonly string[]): string {
  if (names.length <= 1) return names.join('');
  return `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
}

export function downNote(venues: readonly VenueFeed[]): string | null {
  const down = venues.filter((v) => v.state === 'down').map((v) => v.label);
  if (down.length === 0) return null;
  return down.length === 1 ? `The ${down[0]} feed is down.` : `${nameList(down)} feeds are down.`;
}
