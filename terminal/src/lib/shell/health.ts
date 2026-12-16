import type { components } from '../api/schema';

type Feed = components['schemas']['PublicFeed'];

export type FeedState = 'ok' | 'silent' | 'down';

export function feedState(feed: Feed, now: number): FeedState {
  if (!feed.connected) return 'down';
  const limit = feed.silent_after_ms;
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

export function outageSummary(statuses: readonly FeedStatus[]): string | null {
  const count = (state: FeedState) => statuses.filter((s) => s.state === state).length;
  const down = count('down');
  const silent = count('silent');
  const parts = [down > 0 && `${down} DOWN`, silent > 0 && `${silent} SILENT`].filter(Boolean);
  return parts.length === 0 ? null : `FEEDS ${parts.join(', ')}`;
}
