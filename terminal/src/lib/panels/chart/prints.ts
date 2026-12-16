import type { components } from '../../api/schema';
import { VENUES } from '../liq/def';

type Exchange = components['schemas']['Exchange'];

export type ChartEvent =
  | {
      kind: 'liq';
      side: 'long' | 'short';
      notional: number;
      time: number;
      px: number;
      sz: number;
      exchange: Exchange;
      user?: string | undefined;
    }
  | {
      kind: 'whale';
      side: 'buy' | 'sell';
      notional: number;
      time: number;
      px: number;
      sz: number;
      buyer?: string | undefined;
      seller?: string | undefined;
    };

export type WalletRef =
  | { kind: 'address'; role: 'liquidated' | 'buyer' | 'seller'; address: string }
  | { kind: 'missing'; text: string };

export interface Print {
  key: string;
  event: ChartEvent;
  venue: string;
  wallets: WalletRef[];
}

export const eventKey = (e: ChartEvent) => `${e.kind}|${e.side}|${e.time}|${e.notional}`;

export function venueLabel(exchange: Exchange): string {
  return VENUES.find((v) => v.value === exchange)?.label ?? exchange;
}

// Only Hyperliquid prints carry wallets; the CEX liquidation feeds never name the account.
export function printWallets(e: ChartEvent): WalletRef[] {
  if (e.kind === 'liq') {
    if (e.exchange !== 'hyperliquid') {
      return [{ kind: 'missing', text: `${venueLabel(e.exchange)} does not publish the wallet` }];
    }
    return e.user
      ? [{ kind: 'address', role: 'liquidated', address: e.user }]
      : [{ kind: 'missing', text: 'Hyperliquid did not name the wallet for this print' }];
  }
  const wallets: WalletRef[] = [];
  wallets.push(
    e.buyer
      ? { kind: 'address', role: 'buyer', address: e.buyer }
      : { kind: 'missing', text: 'Buyer not known' },
  );
  wallets.push(
    e.seller
      ? { kind: 'address', role: 'seller', address: e.seller }
      : { kind: 'missing', text: 'Seller not known' },
  );
  return wallets;
}

/** Prints whose time falls in the bar starting at `barTime` (seconds), largest first. */
export function printsInBar(
  events: Iterable<ChartEvent>,
  barTime: number,
  intervalMs: number,
): Print[] {
  const out: Print[] = [];
  for (const e of events) {
    if ((Math.floor(e.time / intervalMs) * intervalMs) / 1000 !== barTime) continue;
    out.push({
      key: eventKey(e),
      event: e,
      venue: e.kind === 'liq' ? venueLabel(e.exchange) : 'Hyperliquid',
      wallets: printWallets(e),
    });
  }
  return out.sort((a, b) => b.event.notional - a.event.notional || b.event.time - a.event.time);
}
