import type { components } from '../../api/schema';
import type { Identity } from '../_positions/wallet';

export type Trade = components['schemas']['Trade'];
export type TradeOut = components['schemas']['TradeOut'];

export function tradeKey(t: Trade): string {
  return `${t.coin}|${t.tid}`;
}

export function tradeIdentities(trades: readonly TradeOut[]): [string, Identity][] {
  const out: [string, Identity][] = [];
  for (const t of trades) {
    if (t.buyer) out.push([t.buyer, { label: t.buyer_label ?? null, tags: t.buyer_tags ?? [] }]);
    if (t.seller) {
      out.push([t.seller, { label: t.seller_label ?? null, tags: t.seller_tags ?? [] }]);
    }
  }
  return out;
}

export function passesTrade(t: Trade, f: { minUsd: number; coin: string | null }): boolean {
  return t.notional >= f.minUsd && (f.coin === null || t.coin === f.coin);
}
