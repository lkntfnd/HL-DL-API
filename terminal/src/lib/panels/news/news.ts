import type { components } from '../../api/schema';

export type NewsItem = components['schemas']['NewsItem'];
export type NewsFilter = NewsItem['category'] | 'all';

export const NEWS_CAPACITY = 500;

const str = (v: unknown): string | null => (typeof v === 'string' && v.trim() !== '' ? v : null);

/** The URL when it is an absolute http(s) link, else null. */
export function webUrl(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  try {
    const url = new URL(value);
    return url.protocol === 'https:' || url.protocol === 'http:' ? url.href : null;
  } catch {
    return null;
  }
}

export function parseNewsItem(raw: unknown): NewsItem | null {
  if (typeof raw !== 'object' || raw === null) return null;
  const r = raw as Record<string, unknown>;
  const id = str(r['id']);
  const source = str(r['source']);
  const title = str(r['title']);
  const url = webUrl(r['url']);
  const category = r['category'];
  const published = r['published'];
  if (id === null || source === null || title === null || url === null) return null;
  if (category !== 'crypto' && category !== 'markets') return null;
  if (typeof published !== 'number' || !Number.isFinite(published)) return null;
  return { id, source, category, title, url, published, summary: str(r['summary']) };
}

export function parseNews(raw: unknown): NewsItem[] {
  const items = (raw as { items?: unknown } | null)?.items;
  if (!Array.isArray(items)) throw new Error('expected an items array');
  return mergeNews(
    [],
    items.map(parseNewsItem).filter((i): i is NewsItem => i !== null),
  );
}

export function mergeNews(
  current: readonly NewsItem[],
  incoming: readonly NewsItem[],
  capacity = NEWS_CAPACITY,
): NewsItem[] {
  const byId = new Map<string, NewsItem>();
  for (const item of current) byId.set(item.id, item);
  for (const item of incoming) byId.set(item.id, item);
  return [...byId.values()]
    .sort((a, b) => b.published - a.published || a.id.localeCompare(b.id))
    .slice(0, capacity);
}

export function filterNews(
  items: readonly NewsItem[],
  filter: { category: NewsFilter; text: string },
): NewsItem[] {
  const words = filter.text.toLowerCase().split(/\s+/).filter(Boolean);
  return items.filter((item) => {
    if (filter.category !== 'all' && item.category !== filter.category) return false;
    if (words.length === 0) return true;
    const hay = `${item.title} ${item.source} ${item.summary ?? ''}`.toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}
