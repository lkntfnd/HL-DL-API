import { definePanel } from '../define';

export const SIGNAL_WINDOWS = ['10m', '1h', '24h'] as const;
export type SignalWindow = (typeof SIGNAL_WINDOWS)[number];
export const SIGNAL_SORT_KEYS = [
  'coin',
  'signal',
  'smartChange',
  'dumbChange',
  'smartNet',
  'dumbNet',
] as const;
export type SignalSortKey = (typeof SIGNAL_SORT_KEYS)[number];

export type SmartSettings = {
  tab: 'signals' | 'rankings';
  window: SignalWindow;
  cohort: 'smart' | 'dumb';
  sortKey: SignalSortKey;
  sortDir: 'asc' | 'desc';
};

export default definePanel({
  kind: 'SMART',
  mnemonic: 'SMART',
  title: 'Smart and dumb money',
  description: 'Net positioning of the best and worst wallets on the leaderboard.',
  symbolScoped: false,
  topics: [],
  defaultSettings: {
    tab: 'signals',
    window: '1h',
    cohort: 'smart',
    sortKey: 'smartChange',
    sortDir: 'desc',
  } as SmartSettings,
  fields: {
    tab: {
      type: 'enum',
      label: 'View',
      options: [
        { value: 'signals', label: 'Signals per coin' },
        { value: 'rankings', label: 'Wallet rankings' },
      ],
    },
    window: {
      type: 'enum',
      label: 'Signal window',
      options: SIGNAL_WINDOWS.map((w) => ({ value: w, label: w })),
    },
    cohort: {
      type: 'enum',
      label: 'Ranking cohort',
      options: [
        { value: 'smart', label: 'Smart (top 30-day PnL)' },
        { value: 'dumb', label: 'Dumb (bottom 30-day PnL)' },
      ],
    },
    sortKey: {
      type: 'enum',
      label: 'Sort signals by',
      options: [
        { value: 'smartChange', label: 'Smart net change (size)' },
        { value: 'dumbChange', label: 'Dumb net change (size)' },
        { value: 'smartNet', label: 'Smart net position' },
        { value: 'dumbNet', label: 'Dumb net position' },
        { value: 'signal', label: 'Signal' },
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
  component: () => import('./Smart.svelte'),
});
