import { definePanel } from '../define';
import { GROUPINGS, type Grouping } from './book';

export type BookSettings = {
  grouping: Grouping;
};

export default definePanel({
  kind: 'BOOK',
  mnemonic: 'BOOK',
  title: 'Order book',
  description: 'Hyperliquid order book depth around the mid for one coin.',
  symbolScoped: true,
  topics: [],
  defaultSettings: { grouping: '1' } as BookSettings,
  fields: {
    grouping: {
      type: 'enum',
      label: 'Group price levels (× finest step)',
      options: GROUPINGS.map((value) => ({ value, label: `× ${value}` })),
    },
  },
  component: () => import('./Book.svelte'),
});
