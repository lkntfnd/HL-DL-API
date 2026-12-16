import { definePanel } from '../define';

export const NEAR_SORT_KEYS = ['distance', 'notional', 'coin', 'wallet', 'leverage'] as const;
export type NearSortKey = (typeof NEAR_SORT_KEYS)[number];

export type NearSettings = {
  maxDistancePct: number;
  side: 'all' | 'long' | 'short';
  linkedOnly: boolean;
  hours: '1h' | '6h' | '24h';
  sortKey: NearSortKey;
  sortDir: 'asc' | 'desc';
};

export default definePanel({
  kind: 'NEAR',
  mnemonic: 'NEAR',
  title: 'Near liquidation',
  description: 'Tracked positions closest to their liquidation price.',
  symbolScoped: false,
  topics: [],
  defaultSettings: {
    maxDistancePct: 5,
    side: 'all',
    linkedOnly: false,
    hours: '6h',
    sortKey: 'distance',
    sortDir: 'asc',
  } as NearSettings,
  fields: {
    maxDistancePct: {
      type: 'number',
      label: 'Within this distance of liquidation (%)',
      min: 0.5,
      max: 50,
      step: 0.5,
    },
    side: {
      type: 'enum',
      label: 'Side',
      options: [
        { value: 'all', label: 'Longs and shorts' },
        { value: 'long', label: 'Longs only' },
        { value: 'short', label: 'Shorts only' },
      ],
    },
    linkedOnly: { type: 'bool', label: 'Only the linked coin' },
    hours: {
      type: 'enum',
      label: 'History of the focused row',
      options: [
        { value: '1h', label: 'Last hour' },
        { value: '6h', label: 'Last 6 hours' },
        { value: '24h', label: 'Last 24 hours' },
      ],
    },
    sortKey: {
      type: 'enum',
      label: 'Sort by',
      options: [
        { value: 'distance', label: 'Distance to liquidation' },
        { value: 'notional', label: 'Notional' },
        { value: 'leverage', label: 'Leverage' },
        { value: 'coin', label: 'Coin' },
        { value: 'wallet', label: 'Wallet' },
      ],
    },
    sortDir: {
      type: 'enum',
      label: 'Order',
      options: [
        { value: 'asc', label: 'Ascending' },
        { value: 'desc', label: 'Descending' },
      ],
    },
  },
  component: () => import('./Near.svelte'),
});
