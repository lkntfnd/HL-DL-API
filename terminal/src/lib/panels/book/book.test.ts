import { describe, expect, it } from 'vitest';
import { aggregate, baseTick, parseBook, tickFormat, topOfBook, withCum } from './book';

const raw = {
  coin: 'BTC',
  time: 1_765_890_000_000,
  levels: [
    [
      { px: '99998.0', sz: '2.0', n: 1 },
      { px: '99999.0', sz: '1.5', n: 3 },
      { px: '99990.5', sz: '0.5', n: 1 },
    ],
    [
      { px: '100001.0', sz: '0.75', n: 2 },
      { px: '100003.0', sz: '1.25', n: 1 },
    ],
  ],
};

describe('order book parsing', () => {
  const book = parseBook(raw);

  it('reads string prices into numbers, best price first on each side', () => {
    expect(book).toEqual({
      coin: 'BTC',
      time: 1_765_890_000_000,
      bids: [
        { px: 99999, sz: 1.5, n: 3 },
        { px: 99998, sz: 2, n: 1 },
        { px: 99990.5, sz: 0.5, n: 1 },
      ],
      asks: [
        { px: 100001, sz: 0.75, n: 2 },
        { px: 100003, sz: 1.25, n: 1 },
      ],
    });
  });

  it('refuses bodies that are not an l2 book', () => {
    expect(() => parseBook({})).toThrow('unexpected shape');
    expect(() => parseBook({ coin: 'BTC', levels: [[{ px: 1, sz: '1' }], []] })).toThrow(
      'no numeric price',
    );
  });

  it('derives spread and mid from the best levels', () => {
    expect(topOfBook(book)).toEqual({ bid: 99999, ask: 100001, mid: 100000, spread: 2, bps: 0.2 });
    expect(topOfBook({ ...book, asks: [] })).toBeNull();
  });

  it('finds the finest price step as a power of ten', () => {
    expect(baseTick(book)).toBe(1);
    const eth = parseBook({
      coin: 'ETH',
      levels: [
        [
          { px: '4000.2', sz: '1', n: 1 },
          { px: '4000.1', sz: '1', n: 1 },
        ],
        [],
      ],
    });
    expect(baseTick(eth)).toBe(0.1);
  });
});

describe('order book grouping', () => {
  const book = parseBook(raw);

  it('rounds bids down and asks up into price buckets', () => {
    expect(aggregate(book.bids, 10, 'bid')).toEqual([{ px: 99990, sz: 4, n: 5 }]);
    expect(aggregate(book.asks, 10, 'ask')).toEqual([{ px: 100010, sz: 2, n: 3 }]);
    expect(aggregate([{ px: 4000.15, sz: 1, n: 1 }], 0.1, 'ask')).toEqual([
      { px: 4000.2, sz: 1, n: 1 },
    ]);
    expect(aggregate([{ px: 4000.15, sz: 1, n: 1 }], 0.1, 'bid')).toEqual([
      { px: 4000.1, sz: 1, n: 1 },
    ]);
  });

  it('accumulates size outward from the touch', () => {
    expect(withCum(aggregate(book.bids, 1, 'bid')).map((r) => [r.px, r.cum])).toEqual([
      [99999, 1.5],
      [99998, 3.5],
      [99990, 4],
    ]);
  });
});

describe('order book price labels', () => {
  it('shows as many decimals as the grouping step needs', () => {
    expect(tickFormat(1)(99990)).toBe('99,990');
    expect(tickFormat(0.1)(4000.2)).toBe('4,000.2');
    expect(tickFormat(0.001)(0.5)).toBe('0.500');
  });
});
