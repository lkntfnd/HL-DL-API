import { definePanel } from '../define';
import type { NewsFilter } from './news';

export type NewsSettings = {
  category: NewsFilter;
};

export const CATEGORY_OPTIONS: readonly { value: NewsFilter; label: string }[] = [
  { value: 'all', label: 'ALL' },
  { value: 'crypto', label: 'CRYPTO' },
  { value: 'markets', label: 'MARKETS' },
];

export default definePanel({
  kind: 'NEWS',
  mnemonic: 'NEWS',
  title: 'Headlines',
  description: 'Crypto and stock-market headlines from the server RSS feeds, newest first.',
  symbolScoped: false,
  topics: [],
  defaultSettings: { category: 'all' } as NewsSettings,
  fields: {
    category: { type: 'enum', label: 'Category', options: CATEGORY_OPTIONS },
  },
  component: () => import('./News.svelte'),
});
