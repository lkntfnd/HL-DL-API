import { describe, expect, it } from 'vitest';
import { cursorIndex } from './cursor';

describe('chart keyboard cursor', () => {
  it.each([
    [-1, 'left', 8],
    [-1, 'right', 9],
    [0, 'left', 0],
    [9, 'right', 9],
    [4, 'right', 5],
    [4, 'first', 0],
    [4, 'last', 9],
  ] as const)('from %s moving %s lands on %s of 10', (at, move, expected) => {
    expect(cursorIndex(10, at, move)).toBe(expected);
  });
});
