import type { components } from '../../api/schema';
import { definePanel } from '../define';

export type Venue = components['schemas']['Exchange'];

export const VENUES: readonly { value: Venue; label: string; short: string }[] = [
  { value: 'hyperliquid', label: 'Hyperliquid', short: 'HL' },
  { value: 'binance', label: 'Binance', short: 'BIN' },
  { value: 'bybit', label: 'Bybit', short: 'BYB' },
  { value: 'okx', label: 'OKX', short: 'OKX' },
];

export type LiqSettings = {
  minUsd: number;
  venues: readonly Venue[];
  linkedOnly: boolean;
  flashUsd: number;
};

export default definePanel({
  kind: 'LIQ',
  mnemonic: 'LIQ',
  title: 'Liquidation tape',
  description: 'Live liquidations from Hyperliquid, Binance, Bybit and OKX.',
  symbolScoped: true,
  topics: ['liquidations'],
  defaultSettings: {
    minUsd: 10_000,
    venues: ['hyperliquid', 'binance', 'bybit', 'okx'],
    linkedOnly: false,
    flashUsd: 1_000_000,
  } as LiqSettings,
  fields: {
    minUsd: {
      type: 'number',
      label: 'Minimum notional (USD)',
      min: 0,
      max: 10_000_000,
      step: 1_000,
    },
    venues: { type: 'flags', label: 'Venues', options: VENUES },
    linkedOnly: { type: 'bool', label: 'Only the linked coin' },
    flashUsd: {
      type: 'number',
      label: 'Flash linked panels at (USD)',
      min: 10_000,
      max: 100_000_000,
      step: 10_000,
    },
  },
  component: () => import('./Liq.svelte'),
});
