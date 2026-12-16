import { definePanel } from '../define';
import type { PostSort } from './posts';

export type XfeedSettings = {
  sort: PostSort;
};

export const SORT_OPTIONS: readonly { value: PostSort; label: string }[] = [
  { value: 'engagement', label: 'TOP' },
  { value: 'recent', label: 'NEW' },
];

export default definePanel({
  kind: 'XFEED',
  mnemonic: 'XFEED',
  title: 'X posts',
  description: 'High-engagement posts from X for the server search query, by engagement or time.',
  symbolScoped: false,
  topics: [],
  defaultSettings: { sort: 'engagement' } as XfeedSettings,
  fields: {
    sort: {
      type: 'enum',
      label: 'Order',
      options: [
        { value: 'engagement', label: 'Most engagement first' },
        { value: 'recent', label: 'Newest first' },
      ],
    },
  },
  component: () => import('./Xfeed.svelte'),
});
