import { definePanel } from '../define';

export type HlpSortKey = 'coin' | 'abs' | 'notional' | 'size';

export type HlpSettings = {
  hours: number;
  sortKey: HlpSortKey;
  sortDir: 'asc' | 'desc';
};

export default definePanel({
  kind: 'HLP',
  mnemonic: 'HLP',
  title: 'HLP vault',
  description: 'Positions of the Hyperliquid HLP vaults and their changes.',
  symbolScoped: false,
  topics: ['hlp'],
  defaultSettings: { hours: 24, sortKey: 'abs', sortDir: 'desc' } as HlpSettings,
  fields: {
    hours: { type: 'number', label: 'Look-back (hours)', min: 1, max: 168, step: 1 },
    sortKey: {
      type: 'enum',
      label: 'Sort coins by',
      options: [
        { value: 'abs', label: 'Size of the net position' },
        { value: 'notional', label: 'Signed net position' },
        { value: 'size', label: 'Coin units' },
        { value: 'coin', label: 'Coin' },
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
  component: () => import('./Hlp.svelte'),
});
