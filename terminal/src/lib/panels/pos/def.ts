import { definePanel } from '../define';

export const POS_SORT_KEYS = [
  'wallet',
  'coin',
  'side',
  'size',
  'notional',
  'entry',
  'mark',
  'pnl',
  'leverage',
  'liq',
  'distance',
] as const;
export type PosSortKey = (typeof POS_SORT_KEYS)[number];

export type PosSettings = {
  market: 'all' | 'crypto' | 'hip3';
  side: 'all' | 'long' | 'short';
  minUsd: number;
  linkedOnly: boolean;
  sortKey: PosSortKey;
  sortDir: 'asc' | 'desc';
};

export default definePanel({
  kind: 'POS',
  mnemonic: 'POS',
  title: 'Whale positions',
  description: 'Largest open positions of tracked wallets, longs and shorts.',
  symbolScoped: true,
  allCoinsWithoutSymbol: true,
  topics: ['positions'],
  defaultSettings: {
    market: 'all',
    side: 'all',
    minUsd: 0,
    linkedOnly: true,
    sortKey: 'distance',
    sortDir: 'asc',
  } as PosSettings,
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
    side: {
      type: 'enum',
      label: 'Side',
      options: [
        { value: 'all', label: 'Longs and shorts' },
        { value: 'long', label: 'Longs only' },
        { value: 'short', label: 'Shorts only' },
      ],
    },
    minUsd: {
      type: 'number',
      label: 'Minimum notional (USD)',
      min: 0,
      max: 100_000_000,
      step: 10_000,
    },
    linkedOnly: { type: 'bool', label: 'Only the linked coin' },
    sortKey: {
      type: 'enum',
      label: 'Sort by',
      options: [
        { value: 'distance', label: 'Distance to liquidation' },
        { value: 'notional', label: 'Notional' },
        { value: 'pnl', label: 'Unrealized PnL' },
        { value: 'leverage', label: 'Leverage' },
        { value: 'size', label: 'Size' },
        { value: 'coin', label: 'Coin' },
        { value: 'wallet', label: 'Wallet' },
        { value: 'side', label: 'Side' },
        { value: 'entry', label: 'Entry price' },
        { value: 'mark', label: 'Mark price' },
        { value: 'liq', label: 'Liquidation price' },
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
  component: () => import('./Pos.svelte'),
});
