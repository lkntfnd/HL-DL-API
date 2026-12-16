import type { components } from '../../api/schema';

export type Tag = components['schemas']['Tags'][number];

export interface Identity {
  label: string | null;
  tags: readonly Tag[];
}

export const NO_IDENTITY: Identity = { label: null, tags: [] };

const ADDRESS = /^0x[0-9a-fA-F]{40}$/;

export function parseAddress(input: string): string | null {
  const text = input.trim();
  return ADDRESS.test(text) ? text.toLowerCase() : null;
}

export function addressProblem(input: string): string | null {
  const text = input.trim();
  if (text === '') return 'Enter a wallet address.';
  if (!/^0x/i.test(text)) return 'A wallet address starts with 0x.';
  const body = text.slice(2);
  if (!/^[0-9a-fA-F]*$/.test(body)) return 'Only the characters 0-9 and a-f may follow 0x.';
  if (body.length !== 40) {
    return `An address has 40 hex characters after 0x; this one has ${body.length}.`;
  }
  return null;
}

export function shortAddress(address: string): string {
  return address.length > 10 ? `${address.slice(0, 6)}…${address.slice(-4)}` : address;
}

// `whale` is left out: nearly every tracked wallet carries it, so it would say nothing.
const BADGES: readonly { tag: Tag; text: string; title: string }[] = [
  { tag: 'smart', text: 'SMART', title: 'Top of the leaderboard' },
  { tag: 'dumb', text: 'DUMB', title: 'Bottom of the leaderboard' },
  { tag: 'hlp', text: 'HLP', title: 'Hyperliquid HLP vault' },
  { tag: 'liquidator', text: 'LIQR', title: 'HLP liquidator' },
  { tag: 'watchlist', text: 'WATCH', title: 'On the server watchlist' },
];

export function badges(tags: readonly Tag[]): { text: string; title: string }[] {
  return BADGES.filter((b) => tags.includes(b.tag)).map(({ text, title }) => ({ text, title }));
}

export function describeWallet(address: string, identity: Identity): string {
  const parts = [identity.label, ...badges(identity.tags).map((b) => b.title)].filter(Boolean);
  return parts.length > 0 ? `${address}, ${parts.join(', ')}` : address;
}

const IDENTITY_CAPACITY = 20_000;

export function learnIdentities(
  book: ReadonlyMap<string, Identity>,
  entries: Iterable<readonly [string, Identity]>,
): Map<string, Identity> {
  const next = new Map(book);
  for (const [address, identity] of entries) {
    const key = address.toLowerCase();
    next.delete(key);
    next.set(key, identity);
  }
  for (const key of next.keys()) {
    if (next.size <= IDENTITY_CAPACITY) break;
    next.delete(key);
  }
  return next;
}
