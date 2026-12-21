import { ApiError } from './client';
import type { components, operations } from './schema';
import { call, CHANNELS } from './notify';

type S = components['schemas'];
type Ops = operations;

export type PriceAlert = S['PriceAlert'];
export type AlertDirection = PriceAlert['direction'];
export type AlertState = PriceAlert['state'];
export type PriceAlertList = S['PriceAlertList'];
export type PriceAlertsReason = PriceAlertList['reason'];
export type NewPriceAlert = NonNullable<
  Ops['createPriceAlert']['requestBody']
>['content']['application/json'];
export type PriceAlertPatch = NonNullable<
  Ops['updatePriceAlert']['requestBody']
>['content']['application/json'];

export const PRICE_ALERT_LIMIT = 200;
export const NOTE_MAX = 80;

const BASE = '/api/notify/price_alerts';

const isRecord = (v: unknown): v is Record<string, unknown> =>
  typeof v === 'object' && v !== null && !Array.isArray(v);
const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);

function bad(what: string): never {
  throw new ApiError('http', 200, 'bad_response', `The server sent an unexpected ${what}.`, null);
}

export function parsePriceAlert(raw: unknown): PriceAlert | null {
  if (!isRecord(raw)) return null;
  const { id, coin, direction, state, note } = raw;
  const price = num(raw['price']);
  const created = num(raw['created_ms']);
  if (typeof id !== 'string' || typeof coin !== 'string' || price === null || created === null) {
    return null;
  }
  if (direction !== 'above' && direction !== 'below') return null;
  if (state !== 'armed' && state !== 'triggered') return null;
  const channels = Array.isArray(raw['channels'])
    ? CHANNELS.filter((c) => (raw['channels'] as unknown[]).includes(c))
    : [];
  return {
    id,
    coin,
    price,
    direction,
    note: typeof note === 'string' && note !== '' ? note : null,
    channels,
    state,
    created_ms: created,
    armed_ms: num(raw['armed_ms']) ?? created,
    triggered_ms: num(raw['triggered_ms']),
    triggered_px: num(raw['triggered_px']),
  };
}

export function parsePriceAlertList(raw: unknown): PriceAlertList {
  if (!isRecord(raw) || !Array.isArray(raw['alerts'])) bad('price alert list');
  const reason = raw['reason'];
  return {
    enabled: raw['enabled'] !== false,
    editable: raw['editable'] === true,
    reason: reason === 'admin_required' || reason === 'persistence_required' ? reason : null,
    alerts: raw['alerts'].map(parsePriceAlert).filter((a): a is PriceAlert => a !== null),
  };
}

function parseOne(raw: unknown): PriceAlert {
  return parsePriceAlert(raw) ?? bad('price alert');
}

export async function listPriceAlerts(): Promise<PriceAlertList> {
  return parsePriceAlertList(await call('GET', BASE));
}

export async function createPriceAlert(input: NewPriceAlert): Promise<PriceAlert> {
  return parseOne(await call('POST', BASE, input));
}

export async function patchPriceAlert(id: string, patch: PriceAlertPatch): Promise<PriceAlert> {
  return parseOne(await call('PATCH', `${BASE}/${encodeURIComponent(id)}`, patch));
}

export async function deletePriceAlert(id: string): Promise<void> {
  await call('DELETE', `${BASE}/${encodeURIComponent(id)}`);
}

/** A sentence for the user; the server's own sentence for invalid input and limits. */
export function explainPriceAlertError(error: unknown): string {
  if (!(error instanceof ApiError)) return 'The request failed.';
  const wait =
    error.retryAfterMs !== null ? ` Try again in ${Math.ceil(error.retryAfterMs / 1000)} s.` : '';
  switch (error.code as string) {
    case 'admin_required':
      return 'Price alerts need an admin key.';
    case 'persistence_required':
      return 'The server has no HLDL_DATA_DIR, so it cannot store price alerts.';
    case 'invalid_param':
    case 'limit_reached':
    case 'not_found':
      return error.message;
    case 'rate_limited':
      return `Too many changes in a short time.${wait}`;
    case 'network':
      return 'The server could not be reached.';
    case 'timeout':
      return 'The server did not answer in time.';
    default:
      return error.status === 404
        ? 'This server has no price alerts. Update hldl-server to a version that has them.'
        : `The server answered HTTP ${error.status}: ${error.message}`;
  }
}
