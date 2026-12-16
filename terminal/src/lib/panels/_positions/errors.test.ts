import { describe, expect, it } from 'vitest';
import { ApiError } from '../../api/client';
import { upstreamErrorMessage } from './errors';

const NOW = Date.UTC(2026, 11, 17, 14, 3, 0);
const http = (
  status: number,
  code: ConstructorParameters<typeof ApiError>[2],
  retryMs: number | null,
) => new ApiError('http', status, code, 'server text', retryMs);

describe('upstreamErrorMessage', () => {
  it('explains a fills window that is too large', () => {
    expect(upstreamErrorMessage(http(422, 'fills_window_too_large', null), NOW)).toBe(
      'This window holds more fills than one request can read within the server budget. Pick a shorter window.',
    );
  });

  it('gives the time the key quota allows a retry, from Retry-After', () => {
    expect(upstreamErrorMessage(http(429, 'key_upstream_quota', 21_400), NOW)).toBe(
      'This API key has used its share of the Hyperliquid request budget for now. Try again after 14:03:22 UTC.',
    );
    expect(upstreamErrorMessage(http(429, 'key_upstream_quota', null), NOW)).toBe(
      'This API key has used its share of the Hyperliquid request budget for now. Try again in a minute.',
    );
  });

  it('separates the shared budget, rate limits and upstream failures', () => {
    expect(upstreamErrorMessage(http(503, 'upstream_busy', 5_000), NOW)).toBe(
      'The server has spent its shared Hyperliquid request budget. Try again after 14:03:05 UTC.',
    );
    expect(upstreamErrorMessage(http(429, 'rate_limited', null), NOW)).toBe(
      'Too many requests from this key. Try again shortly.',
    );
    expect(upstreamErrorMessage(http(504, 'upstream_timeout', null), NOW)).toBe(
      'Hyperliquid did not answer. Press R to try again.',
    );
  });

  it('falls back to the frame message for other errors', () => {
    expect(upstreamErrorMessage(new ApiError('network', 0, 'network', 'x', null), NOW)).toBe(
      'The server could not be reached.',
    );
    expect(upstreamErrorMessage(http(500, 'internal_error', null), NOW)).toBe(
      'server text (internal_error).',
    );
  });
});
