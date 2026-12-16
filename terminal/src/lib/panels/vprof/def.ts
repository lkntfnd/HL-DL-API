import { definePanel } from '../define';
import type { ProfileWindow } from '../_market/profile';

export type VprofSettings = {
  window: ProfileWindow;
  buckets: number;
};

export default definePanel({
  kind: 'VPROF',
  mnemonic: 'VPROF',
  title: 'Volume profile',
  description:
    'Traded USD per price bucket split into buys and sells, with the point of control and value area.',
  symbolScoped: true,
  topics: [],
  defaultSettings: { window: '1h', buckets: 50 } as VprofSettings,
  fields: {
    window: {
      type: 'enum',
      label: 'Window',
      options: [
        { value: '15m', label: '15 minutes' },
        { value: '1h', label: '1 hour' },
        { value: '4h', label: '4 hours' },
        { value: '24h', label: '24 hours' },
      ],
    },
    buckets: { type: 'number', label: 'Price buckets', min: 10, max: 200, step: 10 },
  },
  component: () => import('./Vprof.svelte'),
});
