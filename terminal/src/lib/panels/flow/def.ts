import { definePanel } from '../define';
import type { FlowWindow } from './cvd';

export type FlowSettings = {
  window: FlowWindow;
};

export default definePanel({
  kind: 'FLOW',
  mnemonic: 'FLOW',
  title: 'Order flow and CVD',
  description: 'Cumulative volume delta and per-minute buy and sell flow for one coin.',
  symbolScoped: true,
  topics: [],
  defaultSettings: { window: '1h' } as FlowSettings,
  fields: {
    window: {
      type: 'enum',
      label: 'Window',
      options: [
        { value: '5m', label: '5 minutes' },
        { value: '15m', label: '15 minutes' },
        { value: '1h', label: '1 hour' },
        { value: '4h', label: '4 hours' },
        { value: '24h', label: '24 hours' },
      ],
    },
  },
  component: () => import('./Flow.svelte'),
});
