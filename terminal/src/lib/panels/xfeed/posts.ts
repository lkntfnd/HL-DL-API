import type { components, operations } from '../../api/schema';
import { webUrl } from '../news/news';

export type XPost = components['schemas']['XPost'];
export type PostSort = NonNullable<
  NonNullable<operations['getXPosts']['parameters']['query']>['sort']
>;

export type XFeed =
  | { enabled: true; items: XPost[] }
  | { enabled: false; reason: 'no_token' | 'error' | null; items: XPost[] };

export const POST_CAPACITY = 300;

const count = (v: unknown): number | null =>
  typeof v === 'number' && Number.isFinite(v) && v >= 0 ? v : null;
const text = (v: unknown): string | null => (typeof v === 'string' ? v : null);

export function parsePost(raw: unknown): XPost | null {
  if (typeof raw !== 'object' || raw === null) return null;
  const r = raw as Record<string, unknown>;
  const id = text(r['id']);
  const author = text(r['author']);
  const handle = text(r['handle'])?.replace(/^@/, '') ?? null;
  const body = text(r['text']);
  const url = webUrl(r['url']);
  const created = count(r['created']);
  const likes = count(r['likes']);
  const reposts = count(r['reposts']);
  const replies = count(r['replies']);
  const quotes = count(r['quotes']);
  if (
    id === null ||
    author === null ||
    handle === null ||
    body === null ||
    url === null ||
    created === null ||
    likes === null ||
    reposts === null ||
    replies === null ||
    quotes === null
  ) {
    return null;
  }
  const engagement = count(r['engagement']) ?? likes + reposts + replies + quotes;
  return {
    id,
    author,
    handle,
    text: body,
    url,
    created,
    likes,
    reposts,
    replies,
    quotes,
    views: count(r['views']),
    engagement,
  };
}

export function parseXFeed(raw: unknown): XFeed {
  if (typeof raw !== 'object' || raw === null) throw new Error('expected an object');
  const r = raw as Record<string, unknown>;
  const list = Array.isArray(r['items']) ? (r['items'] as unknown[]) : [];
  const items = list.map(parsePost).filter((p): p is XPost => p !== null);
  if (r['enabled'] === true) return { enabled: true, items };
  const reason = r['reason'] === 'no_token' || r['reason'] === 'error' ? r['reason'] : null;
  return { enabled: false, reason, items };
}

export function sortPosts(posts: readonly XPost[], sort: PostSort): XPost[] {
  return [...posts].sort((a, b) =>
    sort === 'engagement'
      ? b.engagement - a.engagement || b.created - a.created
      : b.created - a.created || b.engagement - a.engagement,
  );
}

export function mergePosts(
  current: readonly XPost[],
  incoming: readonly XPost[],
  sort: PostSort,
  capacity = POST_CAPACITY,
): XPost[] {
  const byId = new Map<string, XPost>();
  for (const p of current) byId.set(p.id, p);
  for (const p of incoming) byId.set(p.id, p);
  return sortPosts([...byId.values()], sort).slice(0, capacity);
}

const COMPACT = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 });

export function compactCount(n: number | null): string {
  return n === null ? '--' : COMPACT.format(n);
}
