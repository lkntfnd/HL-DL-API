import { definePanel } from '../define';

export type VenueMeasure = 'total' | 'long' | 'short';
export const LIQ_WINDOWS = ['10m', '1h', '4h', '12h', '24h', '2d', '7d'] as const;
export type LiqWindow = (typeof LIQ_WINDOWS)[number];

export type LstatSettings = {
  measure: VenueMeasure;
  window: LiqWindow;
};

export default definePanel({
  kind: 'LSTAT',
  mnemonic: 'LSTAT',
  title: 'Liquidation totals',
  description: 'Liquidated USD per window and venue, longs against shorts.',
  symbolScoped: false,
  topics: [],
  defaultSettings: { measure: 'total', window: '1h' } as LstatSettings,
  fields: {
    measure: {
      type: 'enum',
      label: 'Venue cells show',
      options: [
        { value: 'total', label: 'All liquidations' },
        { value: 'long', label: 'Longs liquidated' },
        { value: 'short', label: 'Shorts liquidated' },
      ],
    },
    window: {
      type: 'enum',
      label: 'Top coins window',
      options: LIQ_WINDOWS.map((w) => ({ value: w, label: w })),
    },
  },
  component: () => import('./Lstat.svelte'),
});
