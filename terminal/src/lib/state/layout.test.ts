import { describe, expect, it } from 'vitest';
import { leaf, leaves, neighbour, rects, removeLeaf, resize, split, splitLeaf } from './layout';

const grid = split(
  'row',
  [
    split('col', [leaf('a'), leaf('b')], [0.5, 0.5]),
    split('col', [leaf('c'), leaf('d'), leaf('e')]),
  ],
  [0.6, 0.4],
);

describe('splitLeaf', () => {
  it('splits a lone leaf into a two-child split', () => {
    expect(splitLeaf(leaf('a'), 'a', 'row', 'b')).toEqual({
      type: 'split',
      dir: 'row',
      children: [leaf('a'), leaf('b')],
      sizes: [0.5, 0.5],
    });
  });

  it('inserts beside the target when the parent already splits that way', () => {
    const root = split('row', [leaf('a'), leaf('b')], [0.6, 0.4]);
    expect(splitLeaf(root, 'a', 'row', 'n')).toEqual({
      type: 'split',
      dir: 'row',
      children: [leaf('a'), leaf('n'), leaf('b')],
      sizes: [0.3, 0.3, 0.4],
    });
  });

  it('nests a new split when the direction differs', () => {
    const root = split('row', [leaf('a'), leaf('b')], [0.6, 0.4]);
    expect(splitLeaf(root, 'b', 'col', 'n')).toEqual({
      type: 'split',
      dir: 'row',
      children: [leaf('a'), split('col', [leaf('b'), leaf('n')])],
      sizes: [0.6, 0.4],
    });
  });
});

describe('removeLeaf', () => {
  it('gives the freed space to the previous sibling', () => {
    const root = split('row', [leaf('a'), leaf('b'), leaf('c')], [0.2, 0.3, 0.5]);
    expect(removeLeaf(root, 'b')).toEqual(split('row', [leaf('a'), leaf('c')], [0.5, 0.5]));
  });

  it('gives the space of a removed first child to the next one', () => {
    const root = split('row', [leaf('a'), leaf('b'), leaf('c')], [0.2, 0.3, 0.5]);
    expect(removeLeaf(root, 'a')).toEqual(split('row', [leaf('b'), leaf('c')], [0.5, 0.5]));
  });

  it('collapses a split left with one child into that child', () => {
    expect(removeLeaf(grid, 'a')).toEqual(
      split('row', [leaf('b'), split('col', [leaf('c'), leaf('d'), leaf('e')])], [0.6, 0.4]),
    );
  });

  it('flattens a collapsed child into a parent split of the same direction', () => {
    const root = split(
      'row',
      [leaf('a'), split('col', [leaf('b'), split('row', [leaf('c'), leaf('d')])])],
      [0.5, 0.5],
    );
    const result = removeLeaf(root, 'b');
    expect(result).toEqual(split('row', [leaf('a'), leaf('c'), leaf('d')], [0.5, 0.25, 0.25]));
  });

  it('returns null when the last leaf goes', () => {
    expect(removeLeaf(leaf('a'), 'a')).toBeNull();
    expect(removeLeaf(leaf('a'), 'z')).toEqual(leaf('a'));
  });
});

describe('resize', () => {
  it('moves the boundary between two children of the split at a path', () => {
    const result = resize(grid, [1], 0, 0.1);
    const inner = result.type === 'split' ? result.children[1] : null;
    expect(inner?.type === 'split' ? inner.sizes.map((s) => Number(s.toFixed(4))) : null).toEqual([
      0.4333, 0.2333, 0.3333,
    ]);
  });

  it('clamps so neither side drops below the minimum', () => {
    const root = split('row', [leaf('a'), leaf('b')], [0.5, 0.5]);
    expect(resize(root, [], 0, 0.9)).toEqual(split('row', [leaf('a'), leaf('b')], [0.92, 0.08]));
    expect(resize(root, [], 0, -0.9)).toEqual(split('row', [leaf('a'), leaf('b')], [0.08, 0.92]));
  });
});

describe('rects and neighbour', () => {
  it('computes panel rectangles from fractions', () => {
    const r = rects(grid);
    expect(r.get('a')).toEqual({ x: 0, y: 0, w: 0.6, h: 0.5 });
    expect(r.get('b')).toEqual({ x: 0, y: 0.5, w: 0.6, h: 0.5 });
    expect(r.get('e')?.x).toBe(0.6);
    expect(leaves(grid)).toEqual(['a', 'b', 'c', 'd', 'e']);
  });

  it('finds the adjacent panel in each direction', () => {
    expect(neighbour(grid, 'a', 'right')).toBe('c');
    expect(neighbour(grid, 'b', 'right')).toBe('e');
    expect(neighbour(grid, 'e', 'left')).toBe('b');
    expect(neighbour(grid, 'a', 'down')).toBe('b');
    expect(neighbour(grid, 'd', 'up')).toBe('c');
    expect(neighbour(grid, 'a', 'up')).toBeNull();
    expect(neighbour(grid, 'c', 'right')).toBeNull();
  });
});
