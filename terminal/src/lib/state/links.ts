export const LINK_COLORS = ['amber', 'cyan', 'magenta', 'lime'] as const;
export type LinkColor = (typeof LINK_COLORS)[number];
export type Links = Record<LinkColor, string | null>;

export const LINK_LETTER: Record<LinkColor, string> = {
  amber: 'A',
  cyan: 'C',
  magenta: 'M',
  lime: 'L',
};

export function isLinkColor(value: unknown): value is LinkColor {
  return typeof value === 'string' && (LINK_COLORS as readonly string[]).includes(value);
}

export function emptyLinks(): Links {
  return { amber: null, cyan: null, magenta: null, lime: null };
}

const COIN = /^[A-Za-z0-9]{1,20}(:[A-Za-z0-9]{1,20})?$/;

export function isCoin(value: unknown): value is string {
  return typeof value === 'string' && COIN.test(value);
}

export function normalizeCoin(token: string): string {
  const [first, second] = token.split(':');
  if (second === undefined) return (first ?? '').toUpperCase();
  return `${(first ?? '').toLowerCase()}:${second.toUpperCase()}`;
}
