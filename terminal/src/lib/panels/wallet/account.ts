import { distanceToLiqPct } from '../_positions/distance';

export interface AccountSummary {
  accountValue: number | null;
  marginUsed: number | null;
  withdrawable: number | null;
  notional: number | null;
  leverage: number | null;
}

export interface WalletPosition {
  coin: string;
  side: 'long' | 'short';
  size: number;
  entry: number | null;
  mark: number | null;
  value: number | null;
  pnl: number | null;
  leverage: number | null;
  liq: number | null;
  distance: number | null;
  marginUsed: number | null;
}

export interface Account {
  summary: AccountSummary;
  positions: WalletPosition[];
  time: number | null;
}

export interface OpenOrder {
  oid: number;
  coin: string;
  side: 'BUY' | 'SELL';
  kind: string;
  price: number | null;
  size: number | null;
  original: number | null;
  reduceOnly: boolean;
  trigger: string | null;
  time: number | null;
}

type Obj = Record<string, unknown>;

function obj(value: unknown): Obj {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Obj) : {};
}

function num(value: unknown): number | null {
  const n = typeof value === 'string' && value.trim() !== '' ? Number(value) : value;
  return typeof n === 'number' && Number.isFinite(n) ? n : null;
}

function text(value: unknown): string | null {
  return typeof value === 'string' && value !== '' ? value : null;
}

function parsePosition(raw: unknown): WalletPosition | null {
  const p = obj(obj(raw)['position']);
  const coin = text(p['coin']);
  const signed = num(p['szi']);
  if (coin === null || signed === null || signed === 0) return null;
  const size = Math.abs(signed);
  const value = num(p['positionValue']);
  const mark = value === null ? null : value / size;
  const liq = num(p['liquidationPx']);
  return {
    coin,
    side: signed > 0 ? 'long' : 'short',
    size,
    entry: num(p['entryPx']),
    mark,
    value,
    pnl: num(p['unrealizedPnl']),
    leverage: num(obj(p['leverage'])['value']),
    liq,
    distance: distanceToLiqPct(mark, liq),
    marginUsed: num(p['marginUsed']),
  };
}

export function parseAccount(raw: unknown): Account {
  const root = obj(raw);
  const margin = obj(root['marginSummary']);
  const accountValue = num(margin['accountValue']);
  const notional = num(margin['totalNtlPos']);
  const assets = Array.isArray(root['assetPositions']) ? root['assetPositions'] : [];
  return {
    summary: {
      accountValue,
      marginUsed: num(margin['totalMarginUsed']),
      withdrawable: num(root['withdrawable']),
      notional,
      leverage:
        accountValue !== null && accountValue > 0 && notional !== null
          ? notional / accountValue
          : null,
    },
    positions: assets
      .map(parsePosition)
      .filter((p): p is WalletPosition => p !== null)
      .sort((a, b) => (b.value ?? 0) - (a.value ?? 0)),
    time: num(root['time']),
  };
}

function parseOrder(raw: unknown): OpenOrder | null {
  const o = obj(raw);
  const oid = num(o['oid']);
  const coin = text(o['coin']);
  const side = o['side'];
  if (oid === null || coin === null || (side !== 'A' && side !== 'B')) return null;
  const isTrigger = o['isTrigger'] === true;
  const condition = text(o['triggerCondition']);
  return {
    oid,
    coin,
    side: side === 'B' ? 'BUY' : 'SELL',
    kind: text(o['orderType']) ?? 'Limit',
    price: num(o['limitPx']),
    size: num(o['sz']),
    original: num(o['origSz']),
    reduceOnly: o['reduceOnly'] === true,
    trigger: isTrigger ? (condition ?? `at ${num(o['triggerPx']) ?? '?'}`) : null,
    time: num(o['timestamp']),
  };
}

export function parseOrders(raw: unknown): OpenOrder[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .map(parseOrder)
    .filter((o): o is OpenOrder => o !== null)
    .sort((a, b) => (b.time ?? 0) - (a.time ?? 0));
}
