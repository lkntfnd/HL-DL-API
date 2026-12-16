import { describe, expect, it } from 'vitest';
import { countLabel } from '../_feeds/scroll-pin.svelte';
import { filterNews, mergeNews, parseNews, parseNewsItem, webUrl, type NewsItem } from './news';

const item = (id: string, published: number, extra: Partial<NewsItem> = {}): NewsItem => ({
  id,
  source: 'CoinDesk',
  category: 'crypto',
  title: `Title ${id}`,
  url: `https://example.com/${id}`,
  published,
  summary: null,
  ...extra,
});

describe('news parsing', () => {
  it('keeps valid items newest first and drops bad ones', () => {
    const raw = {
      items: [
        { ...item('a', 100), summary: 'One line.' },
        { ...item('b', 300), category: 'markets', source: 'Reuters' },
        { ...item('c', 200), url: 'javascript:alert(1)' },
        { ...item('d', 250), category: 'sports' },
        { ...item('e', 260), title: '   ' },
        { ...item('f', 270), published: '270' },
        'junk',
      ],
    };
    expect(parseNews(raw).map((i) => [i.id, i.category, i.summary])).toEqual([
      ['b', 'markets', null],
      ['a', 'crypto', 'One line.'],
    ]);
  });

  it('refuses a body without an items array', () => {
    expect(() => parseNews({})).toThrow('expected an items array');
  });

  it('accepts only absolute http and https links', () => {
    expect(webUrl('https://x.com/a b')).toBe('https://x.com/a%20b');
    expect(webUrl('http://example.com')).toBe('http://example.com/');
    expect(webUrl('ftp://example.com')).toBeNull();
    expect(webUrl('/relative')).toBeNull();
    expect(webUrl(42)).toBeNull();
    expect(parseNewsItem({ ...item('z', 1), url: 'data:text/html,hi' })).toBeNull();
  });

  it('merges live items by id, newest first, within capacity', () => {
    const merged = mergeNews(
      [item('a', 100), item('b', 200)],
      [item('b', 200, { title: 'Edited' }), item('c', 300), item('d', 50)],
      3,
    );
    expect(merged.map((i) => [i.id, i.title])).toEqual([
      ['c', 'Title c'],
      ['b', 'Edited'],
      ['a', 'Title a'],
    ]);
  });
});

describe('news filters', () => {
  const items = [
    item('1', 3, { title: 'Bitcoin ETF inflows rise', summary: 'BlackRock leads' }),
    item('2', 2, { category: 'markets', source: 'Reuters', title: 'Fed holds rates' }),
    item('3', 1, { category: 'markets', title: 'Nasdaq closes at record' }),
  ];

  it.each([
    ['all', '', ['1', '2', '3']],
    ['crypto', '', ['1']],
    ['markets', '', ['2', '3']],
    ['all', 'reuters', ['2']],
    ['all', 'blackrock bitcoin', ['1']],
    ['all', 'ETF fed', []],
    ['markets', '  RECORD  ', ['3']],
  ] as const)('category %s, text %j -> %j', (category, text, ids) => {
    expect(filterNews(items, { category, text }).map((i) => i.id)).toEqual(ids);
  });
});

describe('countLabel', () => {
  it('uses the singular for one and the plural otherwise', () => {
    expect(countLabel(1, 'headline', 'headlines')).toBe('1 new headline above');
    expect(countLabel(3, 'headline', 'headlines')).toBe('3 new headlines above');
    expect(countLabel(2, 'post', 'posts')).toBe('2 new posts above');
  });
});
