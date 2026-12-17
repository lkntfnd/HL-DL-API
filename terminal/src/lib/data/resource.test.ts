import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../api/client';
import { clock } from './clock.svelte';
import { ABORT_GRACE_MS, EVICT_AFTER_MS, ResourcePool } from './resource.svelte';

interface Call {
  url: string;
  resolve(value: unknown): void;
  reject(error: unknown): void;
}

function setup() {
  const calls: Call[] = [];
  let hidden = false;
  const pool = new ResourcePool({
    fetch: (url) =>
      new Promise((resolve, reject) => {
        calls.push({ url, resolve, reject });
      }),
    now: () => Date.now(),
    random: () => 1,
    hidden: () => hidden,
  });
  return {
    pool,
    calls,
    setHidden(value: boolean) {
      hidden = value;
    },
  };
}

async function settle(): Promise<void> {
  await vi.advanceTimersByTimeAsync(0);
}

describe('ResourcePool', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(1_765_890_000_000);
  });
  afterEach(() => vi.useRealTimers());

  it('shares one request and one result between subscribers of the same key', async () => {
    const { pool, calls } = setup();
    const a = pool.acquire('/api/prices', 10_000);
    const b = pool.acquire('/api/prices', 10_000);
    await settle();
    expect(calls.map((c) => c.url)).toEqual(['/api/prices']);
    calls[0]!.resolve({ count: 1 });
    await settle();
    expect(a.resource.data).toEqual({ count: 1 });
    expect(b.resource).toBe(a.resource);
    expect(a.resource.lastUpdated).toBe(1_765_890_000_000);
  });

  it('polls at the smallest requested interval', async () => {
    const { pool, calls } = setup();
    pool.acquire('/api/prices', 10_000);
    pool.acquire('/api/prices', 2_000);
    await settle();
    calls[0]!.resolve({});
    await settle();
    await vi.advanceTimersByTimeAsync(1_999);
    expect(calls).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(calls).toHaveLength(2);
  });

  it('keeps one request in flight per key', async () => {
    const { pool, calls } = setup();
    const lease = pool.acquire('/api/universe', 1_000);
    await settle();
    lease.refresh();
    await vi.advanceTimersByTimeAsync(5_000);
    expect(calls).toHaveLength(1);
  });

  it('stops polling when the last subscriber leaves and evicts after the grace period', async () => {
    const { pool, calls } = setup();
    const a = pool.acquire('/api/prices', 1_000);
    const b = pool.acquire('/api/prices', 1_000);
    await settle();
    calls[0]!.resolve({ v: 1 });
    await settle();
    a.release();
    expect(pool.stats('/api/prices')).toEqual({ leases: 1, intervalMs: 1_000 });
    b.release();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(calls).toHaveLength(1);
    const again = pool.acquire('/api/prices', 1_000);
    expect(again.resource.data).toEqual({ v: 1 });
    again.release();
    await vi.advanceTimersByTimeAsync(ABORT_GRACE_MS + EVICT_AFTER_MS);
    expect(pool.stats('/api/prices')).toBeNull();
  });

  it('keeps the in-flight request when the only subscriber remounts', async () => {
    const { pool, calls } = setup();
    const first = pool.acquire('/api/alerts/recent.json', 10_000);
    await settle();
    first.release();
    const second = pool.acquire('/api/alerts/recent.json', 10_000);
    await vi.advanceTimersByTimeAsync(ABORT_GRACE_MS);
    expect(calls).toHaveLength(1);
    calls[0]!.resolve({ items: [] });
    await settle();
    expect(second.resource.data).toEqual({ items: [] });
  });

  it('aborts the request once the grace period passes with no subscriber', async () => {
    const { pool, calls } = setup();
    const lease = pool.acquire('/api/alerts/recent.json', 10_000);
    await settle();
    lease.release();
    await vi.advanceTimersByTimeAsync(ABORT_GRACE_MS);
    expect(lease.resource.loading).toBe(false);
    pool.acquire('/api/alerts/recent.json', 10_000);
    await settle();
    expect(calls).toHaveLength(2);
  });

  it('backs off exponentially on errors and honours Retry-After', async () => {
    const { pool, calls } = setup();
    const lease = pool.acquire('/api/movers.json', 1_000);
    await settle();
    calls[0]!.reject(new ApiError('http', 502, 'upstream_error', 'upstream failed', null));
    await settle();
    expect(lease.resource.error?.code).toBe('upstream_error');
    await vi.advanceTimersByTimeAsync(999);
    expect(calls).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(calls).toHaveLength(2);
    calls[1]!.reject(new ApiError('http', 502, 'upstream_error', 'upstream failed', null));
    await settle();
    await vi.advanceTimersByTimeAsync(1_999);
    expect(calls).toHaveLength(2);
    await vi.advanceTimersByTimeAsync(1);
    expect(calls).toHaveLength(3);
    calls[2]!.reject(new ApiError('http', 429, 'rate_limited', 'slow down', 30_000));
    await settle();
    await vi.advanceTimersByTimeAsync(29_999);
    expect(calls).toHaveLength(3);
    await vi.advanceTimersByTimeAsync(1);
    expect(calls).toHaveLength(4);
    calls[3]!.resolve({ ok: true });
    await settle();
    expect(lease.resource.error).toBeNull();
    expect(lease.resource.data).toEqual({ ok: true });
  });

  it('stops after 401 until resumed', async () => {
    const { pool, calls } = setup();
    pool.acquire('/api/status.json', 1_000);
    await settle();
    calls[0]!.reject(new ApiError('http', 401, 'invalid_api_key', 'bad key', null));
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toHaveLength(1);
    pool.resumeAll();
    await settle();
    expect(calls).toHaveLength(2);
  });

  it('pauses while the document is hidden and catches up when visible', async () => {
    const { pool, calls, setHidden } = setup();
    pool.acquire('/api/prices', 1_000);
    await settle();
    calls[0]!.resolve({});
    await settle();
    setHidden(true);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(calls).toHaveLength(1);
    setHidden(false);
    pool.onVisible();
    await settle();
    expect(calls).toHaveLength(2);
  });

  it('marks data stale when the latest refresh failed', async () => {
    const { pool, calls } = setup();
    const lease = pool.acquire('/api/prices', 1_000);
    await settle();
    calls[0]!.resolve({ v: 1 });
    await settle();
    clock.now = Date.now();
    expect(lease.resource.stale).toBe(false);
    await vi.advanceTimersByTimeAsync(1_000);
    calls[1]!.reject(new ApiError('network', 0, 'network', 'unreachable', null));
    await settle();
    clock.now = Date.now();
    expect(lease.resource.stale).toBe(true);
    expect(lease.resource.data).toEqual({ v: 1 });
  });
});
