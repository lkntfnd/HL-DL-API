import { definePanel } from '../define';

export type LmapSettings = {
  bandPct: number;
  rangePct: number;
};

export default definePanel({
  kind: 'LMAP',
  mnemonic: 'LMAP',
  title: 'Liquidation map',
  description: 'Tracked liquidation prices per band around the mark, with cumulative sums.',
  symbolScoped: true,
  topics: [],
  defaultSettings: { bandPct: 0.5, rangePct: 15 } as LmapSettings,
  fields: {
    bandPct: {
      type: 'number',
      label: 'Band (% of mark, step 0.05)',
      min: 0.05,
      max: 5,
      step: 0.05,
    },
    rangePct: {
      type: 'number',
      label: 'Range (± % of mark)',
      min: 1,
      max: 50,
      step: 1,
    },
  },
  component: () => import('./Lmap.svelte'),
});
