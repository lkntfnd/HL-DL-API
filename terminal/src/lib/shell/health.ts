import type { components } from '../api/schema';

type Feed = components['schemas']['PublicFeed'];

const SILENCE_LIMIT_MS: Record<string, number | null> = {
  hyperliquid_ctx: 300_000,
  hyperliquid_whales: 300_000,
  hyperliquid_hlp: 300_000,
  hyperliquid_funding: 300_000,
  polymarket: 300_000,
  hyperliquid_leaderboard: 2_700_000,
  binance_liquidations: null,
  bybit_liquidations: null,
  okx_liquidations: null,
};
const DEFAULT_LIMIT_MS = 60_000;

export type FeedState = 'ok' | 'silent' | 'down';

export function feedState(feed: Feed, now: number): FeedState {
  if (!feed.connected) return 'down';
  const limit = Object.hasOwn(SILENCE_LIMIT_MS, feed.name)
    ? (SILENCE_LIMIT_MS[feed.name] ?? null)
    : DEFAULT_LIMIT_MS;
  if (limit === null || feed.last_message === null) return 'ok';
  return now - feed.last_message > limit ? 'silent' : 'ok';
}

export function feedLabel(name: string): string {
  return name
    .replace(/^hyperliquid_/, 'hl ')
    .replace(/_liquidations$/, ' liq')
    .replace(/_/g, ' ');
}

export interface FeedStatus {
  name: string;
  label: string;
  state: FeedState;
}

export function feedStatuses(feeds: readonly Feed[], now: number): FeedStatus[] {
  return feeds.map((feed) => ({
    name: feed.name,
    label: feedLabel(feed.name),
    state: feedState(feed, now),
  }));
}

export function outageText(statuses: readonly FeedStatus[]): string | null {
  const named = (state: FeedState) =>
    statuses
      .filter((s) => s.state === state)
      .map((s) => s.label.toUpperCase())
      .join(', ');
  const down = named('down');
  const silent = named('silent');
  const parts = [down && `FEEDS DOWN ${down}`, silent && `SILENT ${silent}`].filter(Boolean);
  return parts.length === 0 ? null : parts.join('. ');
}
