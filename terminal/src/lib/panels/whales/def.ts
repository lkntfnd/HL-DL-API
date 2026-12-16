import { definePanel } from '../define';

export type WhalesSettings = {
  minUsd: number;
  linkedOnly: boolean;
  flashUsd: number;
};

export default definePanel({
  kind: 'WHALES',
  mnemonic: 'WHALES',
  title: 'Whale trades',
  description: 'Large Hyperliquid trades with buyer and seller wallets.',
  symbolScoped: true,
  topics: ['whales', 'large_trades'],
  defaultSettings: { minUsd: 25_000, linkedOnly: false, flashUsd: 1_000_000 } as WhalesSettings,
  fields: {
    minUsd: {
      type: 'number',
      label: 'Minimum notional (USD)',
      min: 0,
      max: 100_000_000,
      step: 5_000,
    },
    linkedOnly: { type: 'bool', label: 'Only the linked coin' },
    flashUsd: {
      type: 'number',
      label: 'Flash linked panels at (USD)',
      min: 10_000,
      max: 100_000_000,
      step: 10_000,
    },
  },
  component: () => import('./Whales.svelte'),
});
