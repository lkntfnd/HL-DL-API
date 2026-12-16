import { definePanel } from '../define';

export const MOVER_BY = ['change', 'volume', 'oi_change', 'funding'] as const;
export type MoverBy = (typeof MOVER_BY)[number];
export const MOVER_WINDOWS = ['5m', '15m', '1h', '4h', '24h'] as const;
export type MoverWindow = (typeof MOVER_WINDOWS)[number];
export type MoverSortKey = 'rank' | 'coin' | 'mark';

export type MoversSettings = {
  by: MoverBy;
  window: MoverWindow;
  limit: number;
  sortKey: MoverSortKey;
  sortDir: 'asc' | 'desc';
};

export default definePanel({
  kind: 'MOVERS',
  mnemonic: 'MOVERS',
  title: 'Movers',
  description: 'Coins ranked by price change, volume, open interest change or funding.',
  symbolScoped: false,
  topics: [],
  defaultSettings: {
    by: 'change',
    window: '1h',
    limit: 20,
    sortKey: 'rank',
    sortDir: 'asc',
  } as MoversSettings,
  fields: {
    by: {
      type: 'enum',
      label: 'Rank by',
      options: [
        { value: 'change', label: 'Price change' },
        { value: 'volume', label: 'Traded volume' },
        { value: 'oi_change', label: 'Open interest change' },
        { value: 'funding', label: 'Funding' },
      ],
    },
    window: {
      type: 'enum',
      label: 'Window',
      options: MOVER_WINDOWS.map((w) => ({ value: w, label: w })),
    },
    limit: { type: 'number', label: 'Rows per side', min: 1, max: 100, step: 1 },
    sortKey: {
      type: 'enum',
      label: 'Sort by',
      options: [
        { value: 'rank', label: 'Rank' },
        { value: 'coin', label: 'Coin' },
        { value: 'mark', label: 'Mark price' },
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
  component: () => import('./Movers.svelte'),
});
