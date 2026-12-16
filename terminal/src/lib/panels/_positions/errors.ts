import type { ApiError } from '../../api/client';
import { utcTime } from '../../format';
import { errorMessage } from '../frame';

function retryHint(error: ApiError, now: number, fallback: string): string {
  if (error.retryAfterMs === null) return fallback;
  return `Try again after ${utcTime(now + Math.ceil(error.retryAfterMs / 1000) * 1000)} UTC.`;
}

export function upstreamErrorMessage(error: ApiError, now: number): string {
  switch (error.code) {
    case 'fills_window_too_large':
      return 'This window holds more fills than one request can read within the server budget. Pick a shorter window.';
    case 'key_upstream_quota':
      return `This API key has used its share of the Hyperliquid request budget for now. ${retryHint(error, now, 'Try again in a minute.')}`;
    case 'upstream_busy':
      return `The server has spent its shared Hyperliquid request budget. ${retryHint(error, now, 'Try again in a minute.')}`;
    case 'rate_limited':
      return `Too many requests from this key. ${retryHint(error, now, 'Try again shortly.')}`;
    case 'upstream_error':
    case 'upstream_timeout':
      return 'Hyperliquid did not answer. Press R to try again.';
    case 'invalid_address':
      return 'The server refused the address: it must be 0x followed by 40 hex characters.';
    default:
      return errorMessage(error);
  }
}
