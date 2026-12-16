import { definePanel } from '../define';

export type FundSettings = {
  market: 'crypto' | 'hip3' | 'all';
  unit: 'apr' | 'hourly';
  sortKey: string;
  sortDir: 'asc' | 'desc';
  historyDays: number;
};

export const FUND_SORT_KEY = /^(coin|abs|spread|v:[a-z0-9_-]{1,32})$/;

export default definePanel({
  kind: 'FUND',
  mnemonic: 'FUND',
  title: 'Funding matrix',
  description: 'Funding rates per coin across Hyperliquid, Binance, Bybit and OKX.',
  symbolScoped: false,
  topics: [],
  defaultSettings: {
    market: 'crypto',
    unit: 'apr',
    sortKey: 'v:hyperliquid',
    sortDir: 'desc',
    historyDays: 7,
  } as FundSettings,
  fields: {
    market: {
      type: 'enum',
      label: 'Markets',
      options: [
        { value: 'crypto', label: 'Crypto perps (cross-venue)' },
        { value: 'hip3', label: 'HIP-3 markets' },
        { value: 'all', label: 'All' },
      ],
    },
    unit: {
      type: 'enum',
      label: 'Rate unit',
      options: [
        { value: 'apr', label: 'Annualised (% a year)' },
        { value: 'hourly', label: 'Hourly (% an hour)' },
      ],
    },
    sortKey: {
      type: 'text',
      label: 'Sort by',
      hidden: true,
      pattern: FUND_SORT_KEY,
      placeholder: 'v:hyperliquid',
    },
    sortDir: {
      type: 'enum',
      label: 'Order',
      options: [
        { value: 'desc', label: 'Descending' },
        { value: 'asc', label: 'Ascending' },
      ],
    },
    historyDays: { type: 'number', label: 'History (days)', min: 1, max: 20, step: 1 },
  },
  component: () => import('./Fund.svelte'),
});
