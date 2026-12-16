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
