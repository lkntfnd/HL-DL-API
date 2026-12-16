import { describe, expect, it } from 'vitest';
import { compactCount, mergePosts, parsePost, parseXFeed, sortPosts, type XPost } from './posts';

const post = (id: string, created: number, engagement: number): XPost => ({
  id,
  author: 'Author',
  handle: 'handle',
  text: 'text',
  url: `https://x.com/handle/status/${id}`,
  created,
  likes: engagement,
  reposts: 0,
  replies: 0,
  quotes: 0,
  views: null,
  engagement,
});

describe('X feed parsing', () => {
  it('reads an enabled feed and drops malformed posts', () => {
    const feed = parseXFeed({
      enabled: true,
      reason: null,
      items: [
        {
          id: '1',
          author: 'A',
          handle: '@alice',
          text: 'BTC https://t.co/x',
          url: 'https://x.com/alice/status/1',
          created: 1000,
          likes: 10,
          reposts: 2,
          replies: 3,
          quotes: 1,
          views: 900,
          engagement: 20,
        },
        { id: '2', author: 'B', handle: 'b', text: 't', url: 'javascript:1', created: 1 },
        { id: '3', author: 'C', handle: 'c', text: 't', url: 'https://x.com/c/status/3' },
      ],
    });
    expect(feed).toEqual({
      enabled: true,
      items: [
        {
          id: '1',
          author: 'A',
          handle: 'alice',
          text: 'BTC https://t.co/x',
          url: 'https://x.com/alice/status/1',
          created: 1000,
          likes: 10,
          reposts: 2,
          replies: 3,
          quotes: 1,
          views: 900,
          engagement: 20,
        },
      ],
    });
  });

  it('reports why the feed is off', () => {
    expect(parseXFeed({ enabled: false, reason: 'no_token', items: [] })).toEqual({
      enabled: false,
      reason: 'no_token',
      items: [],
    });
    expect(parseXFeed({ enabled: false, reason: 'surprise' })).toEqual({
      enabled: false,
      reason: null,
      items: [],
    });
    expect(() => parseXFeed('nope')).toThrow('expected an object');
  });

  it('sums the counts when the server sends no engagement score', () => {
    const p = parsePost({
      id: '9',
      author: 'A',
      handle: 'a',
      text: '',
      url: 'https://x.com/a/status/9',
      created: 5,
      likes: 4,
      reposts: 3,
      replies: 2,
      quotes: 1,
      views: null,
    });
    expect(p?.engagement).toBe(10);
    expect(p?.views).toBeNull();
  });
});

describe('X feed ordering', () => {
  const posts = [post('a', 100, 50), post('b', 300, 10), post('c', 200, 50)];

  it('ranks by engagement, newer first on a tie, or by time', () => {
    expect(sortPosts(posts, 'engagement').map((p) => p.id)).toEqual(['c', 'a', 'b']);
    expect(sortPosts(posts, 'recent').map((p) => p.id)).toEqual(['b', 'c', 'a']);
  });

  it('merges a live post in place by id', () => {
    const merged = mergePosts(posts, [post('b', 300, 99), post('d', 400, 1)], 'engagement', 3);
    expect(merged.map((p) => [p.id, p.engagement])).toEqual([
      ['b', 99],
      ['c', 50],
      ['a', 50],
    ]);
  });

  it.each([
    [999, '999'],
    [12_345, '12.3K'],
    [2_000_000, '2M'],
    [null, '--'],
  ])('%s shows as %s', (n, s) => {
    expect(compactCount(n)).toBe(s);
  });
});
