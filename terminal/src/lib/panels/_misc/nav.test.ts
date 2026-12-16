import { describe, expect, it } from 'vitest';
import { navTarget } from './nav';

describe('navTarget', () => {
  it.each([
    ['ArrowDown', 0, 5, 1],
    ['ArrowDown', 4, 5, 4],
    ['ArrowUp', 0, 5, 0],
    ['ArrowUp', 3, 5, 2],
    ['PageDown', 2, 30, 12],
    ['PageUp', 4, 30, 0],
    ['Home', 3, 30, 0],
    ['End', 3, 30, 29],
    ['Enter', 3, 30, null],
    ['ArrowDown', 0, 0, null],
  ])('%s at %s of %s -> %s', (key, index, count, expected) => {
    expect(navTarget(key, index, count)).toBe(expected);
  });
});
