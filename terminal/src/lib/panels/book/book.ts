export interface BookLevel {
  px: number;
  sz: number;
  n: number;
}

export interface Book {
  coin: string;
  time: number;
  bids: BookLevel[];
  asks: BookLevel[];
}

export interface LadderRow extends BookLevel {
  cum: number;
}

export const GROUPINGS = ['1', '2', '5', '10', '20', '50', '100'] as const;
export type Grouping = (typeof GROUPINGS)[number];

function parseSide(raw: unknown): BookLevel[] {
  if (!Array.isArray(raw)) throw new Error('book: a side is not a list');
  return (raw as unknown[]).map((level) => {
    const l = (level ?? {}) as Record<string, unknown>;
    const px = Number(l['px']);
    const sz = Number(l['sz']);
    const n = Number(l['n'] ?? 0);
    if (typeof l['px'] !== 'string' || !Number.isFinite(px) || !Number.isFinite(sz)) {
      throw new Error('book: a level has no numeric price or size');
    }
    return { px, sz, n: Number.isFinite(n) ? n : 0 };
  });
}

export function parseBook(raw: unknown): Book {
  const r = (raw ?? {}) as Record<string, unknown>;
  const levels = r['levels'];
  if (typeof r['coin'] !== 'string' || !Array.isArray(levels) || levels.length !== 2) {
    throw new Error('book: unexpected shape');
  }
  const bids = parseSide(levels[0]).sort((a, b) => b.px - a.px);
  const asks = parseSide(levels[1]).sort((a, b) => a.px - b.px);
  return { coin: r['coin'], time: Number(r['time']) || 0, bids, asks };
}

export function baseTick(book: Book): number {
  let gap = Number.POSITIVE_INFINITY;
  for (const side of [book.bids, book.asks]) {
    for (let i = 1; i < side.length; i++) {
      const d = Math.abs(side[i]!.px - side[i - 1]!.px);
      if (d > 0) gap = Math.min(gap, d);
    }
  }
  const best = book.bids[0]?.px ?? book.asks[0]?.px;
  if (!Number.isFinite(gap)) gap = best ? best * 1e-5 : 1;
  return 10 ** Math.floor(Math.log10(gap) + 1e-9);
}

function decimalsOf(tick: number): number {
  return Math.max(0, Math.ceil(-Math.log10(tick) - 1e-9));
}

export function tickFormat(tick: number): (value: number) => string {
  const decimals = decimalsOf(tick);
  const format = new Intl.NumberFormat('en-US', {
    minimumFractionDigits: decimals,
    maximumFractionDigits: decimals,
  });
  return (value) => format.format(value);
}

export function aggregate(
  levels: readonly BookLevel[],
  tick: number,
  side: 'bid' | 'ask',
): BookLevel[] {
  const decimals = decimalsOf(tick);
  const buckets = new Map<number, BookLevel>();
  for (const level of levels) {
    const k =
      side === 'bid' ? Math.floor(level.px / tick + 1e-9) : Math.ceil(level.px / tick - 1e-9);
    const px = Number((k * tick).toFixed(decimals));
    const bucket = buckets.get(px);
    if (bucket) {
      bucket.sz += level.sz;
      bucket.n += level.n;
    } else {
      buckets.set(px, { px, sz: level.sz, n: level.n });
    }
  }
  return [...buckets.values()].sort((a, b) => (side === 'bid' ? b.px - a.px : a.px - b.px));
}

export function withCum(levels: readonly BookLevel[]): LadderRow[] {
  let cum = 0;
  return levels.map((l) => ({ ...l, cum: (cum += l.sz) }));
}

export function topOfBook(
  book: Book,
): { bid: number; ask: number; mid: number; spread: number; bps: number } | null {
  const bid = book.bids[0]?.px;
  const ask = book.asks[0]?.px;
  if (bid === undefined || ask === undefined) return null;
  const mid = (bid + ask) / 2;
  return { bid, ask, mid, spread: ask - bid, bps: ((ask - bid) / mid) * 10_000 };
}
