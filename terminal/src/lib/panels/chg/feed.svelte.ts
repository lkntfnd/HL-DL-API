import { get } from '../../api/client';
import { LiveFeed } from '../_positions/feed.svelte';
import { changeKey, type PositionChange } from './changes';

export const changeFeed = new LiveFeed({
  events: ['position_change'] as const,
  fromStream: (_name, change: PositionChange) => change,
  backfill: async (signal) => {
    const body = await get(
      '/api/positions/changes.json',
      { query: { hours: 24, limit: 1000 } },
      { signal },
    );
    return {
      events: body.data,
      identities: body.data.map((c) => [c.address, { label: c.label, tags: c.tags }] as const),
    };
  },
  key: changeKey,
  time: (c) => c.time,
  capacity: 1000,
  refreshMs: 60_000,
  what: 'position change history',
});
