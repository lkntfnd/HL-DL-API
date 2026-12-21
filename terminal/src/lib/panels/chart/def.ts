import { definePanel } from '../define';
import type { ProfileWindow } from '../_market/profile';
import type { Interval } from './candles';

export type ChartSettings = {
  interval: Interval;
  liqMap: boolean;
  liqPrints: boolean;
  whales: boolean;
  liqMinUsd: number;
  bandPct: number;
  rangePct: number;
  buckets: boolean;
  bucketWindow: ProfileWindow;
  bucketCount: number;
  alerts: boolean;
};

export default definePanel({
  kind: 'CHART',
  mnemonic: 'CHART',
  title: 'Price chart',
  description:
    'Candles with the liquidation map, liquidation and whale prints, and traded volume per price bucket.',
  symbolScoped: true,
  topics: ['liquidations', 'whales', 'mids'],
  defaultSettings: {
    interval: '15m',
    liqMap: true,
    liqPrints: true,
    whales: true,
    liqMinUsd: 50_000,
    bandPct: 0.25,
    rangePct: 15,
    buckets: false,
    bucketWindow: '4h',
    bucketCount: 80,
    alerts: true,
  } as ChartSettings,
  fields: {
    interval: {
      type: 'enum',
      label: 'Candle interval',
      options: [
        { value: '1m', label: '1 minute' },
        { value: '5m', label: '5 minutes' },
        { value: '15m', label: '15 minutes' },
        { value: '1h', label: '1 hour' },
        { value: '4h', label: '4 hours' },
        { value: '1d', label: '1 day' },
      ],
    },
    liqMap: { type: 'bool', label: 'Liquidation map behind the candles' },
    liqPrints: { type: 'bool', label: 'Liquidation prints' },
    whales: { type: 'bool', label: 'Whale trades' },
    liqMinUsd: {
      type: 'number',
      label: 'Smallest liquidation print (USD)',
      min: 0,
      max: 10_000_000,
      step: 10_000,
    },
    bandPct: {
      type: 'number',
      label: 'Map band (% of mark, step 0.05)',
      min: 0.05,
      max: 5,
      step: 0.05,
    },
    rangePct: {
      type: 'number',
      label: 'Map range (± % of mark)',
      min: 1,
      max: 50,
      step: 1,
    },
    buckets: { type: 'bool', label: 'Price buckets at the right edge' },
    bucketWindow: {
      type: 'enum',
      label: 'Price bucket window',
      options: [
        { value: '15m', label: '15 minutes' },
        { value: '1h', label: '1 hour' },
        { value: '4h', label: '4 hours' },
        { value: '24h', label: '24 hours' },
      ],
    },
    bucketCount: { type: 'number', label: 'Price buckets', min: 10, max: 200, step: 10 },
    alerts: { type: 'bool', label: 'Price alert lines' },
  },
  component: () => import('./Chart.svelte'),
});
