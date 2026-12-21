import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { knownTopics, StreamHub } from './stream.svelte';

const OLD_SERVER =
  'topics must be a comma-separated subset of: liquidations, whales, poly, large_trades, positions, hlp, mids, news, x';

const topicsOf = (url: string): string[] =>
  (new URL(url, 'http://terminal.test').searchParams.get('topics') ?? '').split(',');

function refuse(error: string): Response {
  return new Response(JSON.stringify({ code: 'invalid_topic', error }), {
    status: 400,
    headers: { 'content-type': 'application/json' },
  });
}

const open = (): Response => new Response(new ReadableStream<Uint8Array>(), { status: 200 });

function serve(...replies: (() => Response)[]): string[] {
  const urls: string[] = [];
  vi.stubGlobal(
    'fetch',
    vi.fn(async (url: string) => {
      urls.push(url);
      return (replies[urls.length - 1] ?? open)();
    }),
  );
  return urls;
}

describe('knownTopics', () => {
  it('reads the topic list from the server message', () => {
    expect([...(knownTopics(OLD_SERVER) ?? [])]).toEqual([
      'liquidations',
      'whales',
      'poly',
      'large_trades',
      'positions',
      'hlp',
      'mids',
      'news',
      'x',
    ]);
    expect(knownTopics('HTTP 400')).toBeNull();
    expect(knownTopics('topics must be a comma-separated subset of: ')).toBeNull();
  });
});

describe('StreamHub', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.spyOn(console, 'warn').mockImplementation(() => undefined);
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it('drops topics an older server does not know and reconnects with the rest', async () => {
    const urls = serve(() => refuse(OLD_SERVER), open);
    const hub = new StreamHub();
    hub.on('liquidation', () => undefined);
    hub.on('price_alerts_changed', () => undefined);
    hub.setEnabled(true);
    await vi.advanceTimersByTimeAsync(250);
    await vi.waitFor(() => expect(hub.status.phase).toBe('open'));
    expect(urls.map(topicsOf)).toEqual([['liquidations', 'price_alerts'], ['liquidations']]);
    expect(hub.status).toMatchObject({ phase: 'open', topics: ['liquidations'] });
    expect(hub.topics()).toEqual(['liquidations']);

    hub.on('whale_trade', () => undefined);
    await vi.advanceTimersByTimeAsync(250);
    await vi.waitFor(() => expect(urls).toHaveLength(3));
    expect(topicsOf(urls[2] ?? '')).toEqual(['liquidations', 'whales']);
    hub.setEnabled(false);
  });

  it('goes idle when every topic is unknown to the server', async () => {
    const urls = serve(() => refuse(OLD_SERVER));
    const hub = new StreamHub();
    hub.on('price_alert', () => undefined);
    hub.setEnabled(true);
    await vi.advanceTimersByTimeAsync(250);
    await vi.waitFor(() => expect(hub.status.phase).toBe('idle'));
    expect(urls).toHaveLength(1);
    hub.setEnabled(false);
  });

  it('waits and retries when the refusal names no unknown topic', async () => {
    const urls = serve(() => refuse('topics must be a comma-separated subset of: liquidations'));
    const hub = new StreamHub();
    hub.on('liquidation', () => undefined);
    hub.setEnabled(true);
    await vi.advanceTimersByTimeAsync(250);
    await vi.waitFor(() => expect(hub.status.phase).toBe('waiting'));
    expect(urls).toHaveLength(1);
    expect(hub.topics()).toEqual(['liquidations']);
    hub.setEnabled(false);
  });
});
