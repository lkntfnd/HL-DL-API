import type { components } from '../../api/schema';
import { direction } from '../../format';
import type { Identity, Tag } from '../_positions/wallet';

export type PositionChange = components['schemas']['PositionChange'];
export type ChangeKind = components['schemas']['ChangeKind'];

export const CHANGE_KINDS: readonly {
  value: ChangeKind;
  label: string;
  word: string;
  short: string;
}[] = [
  { value: 'opened', label: 'Opened', word: 'OPENED', short: 'OPEN' },
  { value: 'increased', label: 'Increased', word: 'INCREASED', short: 'INC' },
  { value: 'reduced', label: 'Reduced', word: 'REDUCED', short: 'RED' },
  { value: 'flipped', label: 'Flipped', word: 'FLIPPED', short: 'FLIP' },
  { value: 'closed', label: 'Closed', word: 'CLOSED', short: 'CLOSE' },
];

const WORD = Object.fromEntries(CHANGE_KINDS.map((k) => [k.value, k.word])) as Record<
  ChangeKind,
  string
>;

export interface ChangeView {
  word: string;
  side: 'LONG' | 'SHORT' | null;
  delta: number;
  tone: 'up' | 'down' | 'flat';
}

function sideOf(size: number): 'LONG' | 'SHORT' | null {
  return size > 0 ? 'LONG' : size < 0 ? 'SHORT' : null;
}

export function describeChange(c: PositionChange): ChangeView {
  const delta = c.size_after - c.size_before;
  const held = c.kind === 'closed' || c.kind === 'reduced' ? c.size_before : c.size_after;
  return { word: WORD[c.kind], side: sideOf(held), delta, tone: direction(delta) };
}

export function changeKey(c: PositionChange): string {
  return `${c.address}|${c.coin}|${c.time}|${c.kind}|${c.size_after}`;
}

export interface ChangeFilter {
  kinds: readonly ChangeKind[];
  minUsd: number;
  tags: readonly Tag[];
  coin: string | null;
}

export function passes(c: PositionChange, identity: Identity, f: ChangeFilter): boolean {
  return (
    f.kinds.includes(c.kind) &&
    c.delta_usd >= f.minUsd &&
    (f.coin === null || c.coin === f.coin) &&
    (f.tags.length === 0 || f.tags.some((t) => identity.tags.includes(t)))
  );
}
