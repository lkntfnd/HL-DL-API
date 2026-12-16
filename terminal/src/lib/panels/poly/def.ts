import { definePanel } from '../define';

export type PolyTab = 'tape' | 'leaders';

export type PolySettings = {
  minUsd: number;
  tab: PolyTab;
};

export default definePanel({
  kind: 'POLY',
  mnemonic: 'POLY',
  title: 'Polymarket whales',
  description: 'Large Polymarket fills and the wallets behind them.',
  symbolScoped: false,
  topics: ['poly'],
  defaultSettings: { minUsd: 5_000, tab: 'tape' } as PolySettings,
  fields: {
    minUsd: {
      type: 'number',
      label: 'Minimum fill (USD)',
      min: 0,
      max: 10_000_000,
      step: 1_000,
    },
    tab: {
      type: 'enum',
      label: 'View',
      hidden: true,
      options: [
        { value: 'tape', label: 'Tape' },
        { value: 'leaders', label: 'Leaderboard' },
      ],
    },
  },
  component: () => import('./Poly.svelte'),
});
