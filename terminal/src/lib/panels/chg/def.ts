import { definePanel } from '../define';
import { CHANGE_KINDS, type ChangeKind } from './changes';

export const TAG_FILTERS = [
  { value: 'smart', label: 'Smart money', short: 'SMART' },
  { value: 'dumb', label: 'Dumb money', short: 'DUMB' },
] as const;
export type TagFilter = (typeof TAG_FILTERS)[number]['value'];

export type ChgSettings = {
  kinds: readonly ChangeKind[];
  minUsd: number;
  tags: readonly TagFilter[];
  linkedOnly: boolean;
  flashUsd: number;
};

export default definePanel({
  kind: 'CHG',
  mnemonic: 'CHG',
  title: 'Position changes',
  description: 'Opened, increased, reduced, closed and flipped positions of tracked wallets.',
  symbolScoped: true,
  topics: ['positions'],
  defaultSettings: {
    kinds: ['opened', 'increased', 'reduced', 'flipped', 'closed'],
    minUsd: 50_000,
    tags: [],
    linkedOnly: false,
    flashUsd: 1_000_000,
  } as ChgSettings,
  fields: {
    kinds: {
      type: 'flags',
      label: 'Kinds',
      options: CHANGE_KINDS.map(({ value, label }) => ({ value, label })),
    },
    minUsd: {
      type: 'number',
      label: 'Minimum change (USD)',
      min: 0,
      max: 100_000_000,
      step: 10_000,
    },
    tags: { type: 'flags', label: 'Only wallets tagged', options: TAG_FILTERS },
    linkedOnly: { type: 'bool', label: 'Only the linked coin' },
    flashUsd: {
      type: 'number',
      label: 'Flash linked panels at (USD)',
      min: 10_000,
      max: 100_000_000,
      step: 10_000,
    },
  },
  component: () => import('./Chg.svelte'),
});
