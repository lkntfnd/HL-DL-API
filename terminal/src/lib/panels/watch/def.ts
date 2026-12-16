import { definePanel } from '../define';

export const WATCH_SORT_KEYS = ['coin', 'mid', 'change', 'funding', 'oi', 'volume'] as const;
export type WatchSortKey = (typeof WATCH_SORT_KEYS)[number];

export type WatchSettings = {
  market: 'all' | 'crypto' | 'hip3';
  sortKey: WatchSortKey;
  sortDir: 'asc' | 'desc';
};

export default definePanel({
  kind: 'WATCH',
  mnemonic: 'WATCH',
  title: 'Quote monitor',
  description: 'Mid, change, funding, open interest and volume for every market.',
  symbolScoped: false,
  topics: ['mids'],
  defaultSettings: { market: 'all', sortKey: 'volume', sortDir: 'desc' } as WatchSettings,
  fields: {
    market: {
      type: 'enum',
      label: 'Market',
      options: [
        { value: 'all', label: 'All perps' },
        { value: 'crypto', label: 'Main dex' },
        { value: 'hip3', label: 'HIP-3 dexes' },
      ],
    },
    sortKey: {
      type: 'enum',
      label: 'Sort by',
      options: [
        { value: 'coin', label: 'Coin' },
        { value: 'mid', label: 'Mid' },
        { value: 'change', label: '24h change' },
        { value: 'funding', label: 'Funding' },
        { value: 'oi', label: 'Open interest' },
        { value: 'volume', label: '24h volume' },
      ],
    },
    sortDir: {
      type: 'enum',
      label: 'Order',
      options: [
        { value: 'desc', label: 'Descending' },
        { value: 'asc', label: 'Ascending' },
      ],
    },
  },
  component: () => import('./Watch.svelte'),
});
