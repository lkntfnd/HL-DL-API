import { definePanel } from '../define';

export const OI_WINDOWS = ['5m', '15m', '1h', '4h', '24h'] as const;
export type OiWindow = (typeof OI_WINDOWS)[number];
export const OI_HOURS = [1, 4, 12, 24, 48] as const;
export const OI_SORT_KEYS = ['coin', 'to', 'abs', 'pct', 'price'] as const;
export type OiSortKey = (typeof OI_SORT_KEYS)[number];

export type OiSettings = {
  hours: number;
  window: OiWindow;
  sortKey: OiSortKey;
  sortDir: 'asc' | 'desc';
};

export default definePanel({
  kind: 'OI',
  mnemonic: 'OI',
  title: 'Open interest',
  description: 'Open interest history and the largest open interest changes across coins.',
  symbolScoped: true,
  allCoinsWithoutSymbol: true,
  topics: [],
  defaultSettings: { hours: 24, window: '1h', sortKey: 'abs', sortDir: 'desc' } as OiSettings,
  fields: {
    hours: { type: 'number', label: 'Coin history (hours)', min: 1, max: 48, step: 1 },
    window: {
      type: 'enum',
      label: 'Market change window',
      options: OI_WINDOWS.map((w) => ({ value: w, label: w })),
    },
    sortKey: {
      type: 'enum',
      label: 'Sort market table by',
      options: [
        { value: 'abs', label: 'Size of the USD change' },
        { value: 'pct', label: 'Change in percent' },
        { value: 'price', label: 'Price change' },
        { value: 'to', label: 'Open interest now' },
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
  component: () => import('./Oi.svelte'),
});
