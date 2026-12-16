export type SplitDir = 'row' | 'col';

export type LayoutNode =
  | { type: 'split'; dir: SplitDir; children: LayoutNode[]; sizes: number[] }
  | { type: 'leaf'; panelId: string };

export type Direction = 'left' | 'right' | 'up' | 'down';

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export const MIN_SIZE = 0.08;

const round = (n: number) => Math.round(n * 1e6) / 1e6;

export function leaf(panelId: string): LayoutNode {
  return { type: 'leaf', panelId };
}

export function split(dir: SplitDir, children: LayoutNode[], sizes?: number[]): LayoutNode {
  return {
    type: 'split',
    dir,
    children,
    sizes: sizes ?? children.map(() => 1 / children.length),
  };
}

export function leaves(node: LayoutNode): string[] {
  return node.type === 'leaf' ? [node.panelId] : node.children.flatMap(leaves);
}

function normalize(sizes: number[]): number[] {
  const total = sizes.reduce((a, b) => a + b, 0);
  return sizes.map((s) => s / total);
}

export function splitLeaf(
  root: LayoutNode,
  target: string,
  dir: SplitDir,
  newPanelId: string,
): LayoutNode {
  if (root.type === 'leaf') {
    return root.panelId === target ? split(dir, [root, leaf(newPanelId)]) : root;
  }
  const index = root.children.findIndex((c) => c.type === 'leaf' && c.panelId === target);
  if (index !== -1 && root.dir === dir) {
    const half = (root.sizes[index] ?? 0) / 2;
    const children = [...root.children];
    children.splice(index + 1, 0, leaf(newPanelId));
    const sizes = [...root.sizes];
    sizes.splice(index, 1, half, half);
    return { ...root, children, sizes };
  }
  return { ...root, children: root.children.map((c) => splitLeaf(c, target, dir, newPanelId)) };
}

export function removeLeaf(root: LayoutNode, target: string): LayoutNode | null {
  if (root.type === 'leaf') return root.panelId === target ? null : root;
  const children: LayoutNode[] = [];
  const sizes: number[] = [];
  let removedAt = -1;
  let freed = 0;
  root.children.forEach((child, i) => {
    const next = removeLeaf(child, target);
    const share = root.sizes[i] ?? 0;
    if (next === null) {
      removedAt = i;
      freed = share;
      return;
    }
    children.push(next);
    sizes.push(share);
  });
  if (children.length === 0) return null;
  if (removedAt !== -1) {
    const heir = Math.max(removedAt - 1, 0);
    sizes[heir] = (sizes[heir] ?? 0) + freed;
  }
  if (children.length === 1) return children[0]!;
  const flat: LayoutNode[] = [];
  const flatSizes: number[] = [];
  children.forEach((child, i) => {
    const share = sizes[i] ?? 0;
    if (child.type === 'split' && child.dir === root.dir) {
      child.children.forEach((grandchild, j) => {
        flat.push(grandchild);
        flatSizes.push(share * (child.sizes[j] ?? 0));
      });
    } else {
      flat.push(child);
      flatSizes.push(share);
    }
  });
  return { ...root, children: flat, sizes: normalize(flatSizes) };
}

export function resize(
  root: LayoutNode,
  path: readonly number[],
  index: number,
  delta: number,
): LayoutNode {
  if (path.length > 0) {
    if (root.type !== 'split') return root;
    const [head, ...rest] = path;
    return {
      ...root,
      children: root.children.map((c, i) => (i === head ? resize(c, rest, index, delta) : c)),
    };
  }
  if (root.type !== 'split') return root;
  const a = root.sizes[index];
  const b = root.sizes[index + 1];
  if (a === undefined || b === undefined) return root;
  const pair = a + b;
  const nextA = Math.min(Math.max(a + delta, MIN_SIZE), pair - MIN_SIZE);
  const sizes = [...root.sizes];
  sizes[index] = round(nextA);
  sizes[index + 1] = round(pair - nextA);
  return { ...root, sizes };
}

export function rects(
  root: LayoutNode,
  area: Rect = { x: 0, y: 0, w: 1, h: 1 },
): Map<string, Rect> {
  const out = new Map<string, Rect>();
  const walk = (node: LayoutNode, r: Rect) => {
    if (node.type === 'leaf') {
      out.set(node.panelId, r);
      return;
    }
    let offset = 0;
    node.children.forEach((child, i) => {
      const share = node.sizes[i] ?? 0;
      walk(
        child,
        node.dir === 'row'
          ? { x: r.x + r.w * offset, y: r.y, w: r.w * share, h: r.h }
          : { x: r.x, y: r.y + r.h * offset, w: r.w, h: r.h * share },
      );
      offset += share;
    });
  };
  walk(root, area);
  return out;
}

const EPS = 1e-9;

function overlap(a0: number, a1: number, b0: number, b1: number): number {
  return Math.min(a1, b1) - Math.max(a0, b0);
}

export function neighbour(root: LayoutNode, from: string, direction: Direction): string | null {
  const all = rects(root);
  const origin = all.get(from);
  if (!origin) return null;
  const horizontal = direction === 'left' || direction === 'right';
  let best: { id: string; gap: number; centre: number } | null = null;
  for (const [id, r] of all) {
    if (id === from) continue;
    const gap =
      direction === 'right'
        ? r.x - (origin.x + origin.w)
        : direction === 'left'
          ? origin.x - (r.x + r.w)
          : direction === 'down'
            ? r.y - (origin.y + origin.h)
            : origin.y - (r.y + r.h);
    if (gap < -EPS) continue;
    const shared = horizontal
      ? overlap(origin.y, origin.y + origin.h, r.y, r.y + r.h)
      : overlap(origin.x, origin.x + origin.w, r.x, r.x + r.w);
    if (shared <= EPS) continue;
    const centre = horizontal
      ? Math.abs(r.y + r.h / 2 - (origin.y + origin.h / 2))
      : Math.abs(r.x + r.w / 2 - (origin.x + origin.w / 2));
    if (
      !best ||
      gap < best.gap - EPS ||
      (Math.abs(gap - best.gap) <= EPS && centre < best.centre)
    ) {
      best = { id, gap, centre };
    }
  }
  return best?.id ?? null;
}
