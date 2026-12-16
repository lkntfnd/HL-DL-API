import { describe, expect, it } from 'vitest';
import { ariaSort, nextSort, rowTarget, sortBy } from './table';

type R = { id: string; v: number | null };
const rows: R[] = [
  { id: 'a', v: 3 },
  { id: 'b', v: null },
  { id: 'c', v: 1 },
  { id: 'd', v: 3 },
];
const tie = (x: R, y: R) => x.id.localeCompare(y.id);

describe('sortBy', () => {
  it('keeps unknown values last in both directions and breaks ties', () => {
    expect(sortBy(rows, (r) => r.v, 'asc', tie).map((r) => r.id)).toEqual(['c', 'a', 'd', 'b']);
    expect(sortBy(rows, (r) => r.v, 'desc', tie).map((r) => r.id)).toEqual(['a', 'd', 'c', 'b']);
  });

  it('sorts text', () => {
    expect(sortBy(rows, (r) => r.id, 'desc', tie).map((r) => r.id)).toEqual(['d', 'c', 'b', 'a']);
  });
});

describe('sort state', () => {
  it('flips the direction on the same key and starts a new key at its first direction', () => {
    expect(nextSort({ key: 'a', dir: 'asc' }, 'a', 'desc')).toEqual({ key: 'a', dir: 'desc' });
    expect(nextSort({ key: 'a', dir: 'asc' }, 'b', 'desc')).toEqual({ key: 'b', dir: 'desc' });
    expect(ariaSort({ key: 'a', dir: 'desc' }, 'a')).toBe('descending');
    expect(ariaSort({ key: 'a', dir: 'desc' }, 'b')).toBe('none');
  });
});

describe('rowTarget', () => {
  it.each([
    ['ArrowDown', 3, 10, 4],
    ['ArrowDown', 9, 10, 9],
    ['ArrowUp', 0, 10, 0],
    ['PageDown', 3, 10, 9],
    ['PageUp', 25, 30, 5],
    ['Home', 7, 10, 0],
    ['End', 0, 10, 9],
    ['Enter', 0, 10, null],
    ['ArrowDown', 0, 0, null],
  ])('%s from %s of %s -> %s', (key, index, count, target) => {
    expect(rowTarget(key, index, count)).toBe(target);
  });
});
