import {
  ApiError,
  buildUrl,
  fetchJson,
  isAbort,
  type JsonOf,
  type JsonPath,
  type RequestArgs,
} from '../api/client';
import { backoffDelay } from '../api/backoff';
import { clock } from './clock.svelte';

export class Resource<T> {
  data = $state.raw<T | null>(null);
  error = $state.raw<ApiError | null>(null);
  loading = $state(false);
  lastUpdated = $state<number | null>(null);
  intervalMs = $state(0);

  constructor(readonly url: string) {}

  get stale(): boolean {
    if (this.lastUpdated === null) return false;
    return this.error !== null || clock.now - this.lastUpdated > this.intervalMs * 2 + 5_000;
  }
}

export interface Lease<T> {
  readonly resource: Resource<T>;
  release(): void;
  refresh(): void;
}

export interface PoolDeps {
  fetch(url: string, signal: AbortSignal): Promise<unknown>;
  now(): number;
  random(): number;
  hidden(): boolean;
}

interface Entry {
  resource: Resource<unknown>;
  parse: (raw: unknown) => unknown;
  leases: Map<number, number>;
  timer: ReturnType<typeof setTimeout> | null;
  dueAt: number;
  controller: AbortController | null;
  failures: number;
  stopped: boolean;
  evictTimer: ReturnType<typeof setTimeout> | null;
}

const MAX_BACKOFF_MS = 5 * 60_000;
export const EVICT_AFTER_MS = 60_000;
/** A panel that remounts within this window keeps its in-flight request instead of starting a second one. */
export const ABORT_GRACE_MS = 1_000;

export class ResourcePool {
  #entries = new Map<string, Entry>();
  #nextLease = 1;

  constructor(private readonly deps: PoolDeps) {}

  acquire<T>(url: string, intervalMs: number, parse?: (raw: unknown) => T): Lease<T> {
    let entry = this.#entries.get(url);
    if (!entry) {
      entry = {
        resource: new Resource<unknown>(url),
        parse: parse ?? ((raw) => raw),
        leases: new Map(),
        timer: null,
        dueAt: 0,
        controller: null,
        failures: 0,
        stopped: false,
        evictTimer: null,
      };
      this.#entries.set(url, entry);
    }
    if (entry.evictTimer !== null) clearTimeout(entry.evictTimer);
    entry.evictTimer = null;
    const id = this.#nextLease++;
    entry.leases.set(id, intervalMs);
    this.#retune(entry);
    const e = entry;
    let released = false;
    return {
      resource: entry.resource as Resource<T>,
      release: () => {
        if (released) return;
        released = true;
        this.#release(url, e, id);
      },
      refresh: () => {
        e.stopped = false;
        e.failures = 0;
        this.#schedule(e, 0);
      },
    };
  }

  onVisible(): void {
    const now = this.deps.now();
    for (const entry of this.#entries.values()) {
      if (entry.leases.size > 0 && !entry.stopped && entry.dueAt <= now) this.#schedule(entry, 0);
    }
  }

  resumeAll(): void {
    for (const entry of this.#entries.values()) {
      if (!entry.stopped) continue;
      entry.stopped = false;
      entry.failures = 0;
      if (entry.leases.size > 0) this.#schedule(entry, 0);
    }
  }

  stats(url: string): { leases: number; intervalMs: number } | null {
    const entry = this.#entries.get(url);
    return entry ? { leases: entry.leases.size, intervalMs: entry.resource.intervalMs } : null;
  }

  #retune(entry: Entry): void {
    const interval = Math.min(...entry.leases.values());
    entry.resource.intervalMs = interval;
    if (entry.stopped || entry.controller !== null) return;
    const last = entry.resource.lastUpdated;
    const now = this.deps.now();
    if (last === null && entry.timer === null) {
      this.#schedule(entry, 0);
      return;
    }
    const due = entry.failures > 0 ? entry.dueAt : (last ?? now) + interval;
    if (entry.timer === null || due < entry.dueAt) this.#schedule(entry, Math.max(0, due - now));
  }

  #release(url: string, entry: Entry, id: number): void {
    entry.leases.delete(id);
    if (entry.leases.size > 0) {
      entry.resource.intervalMs = Math.min(...entry.leases.values());
      return;
    }
    if (entry.timer !== null) clearTimeout(entry.timer);
    entry.timer = null;
    entry.evictTimer = setTimeout(() => {
      if (entry.leases.size > 0) return;
      entry.controller?.abort();
      entry.controller = null;
      entry.resource.loading = false;
      entry.evictTimer = setTimeout(() => {
        if (entry.leases.size === 0) this.#entries.delete(url);
      }, EVICT_AFTER_MS);
    }, ABORT_GRACE_MS);
  }

  #schedule(entry: Entry, delay: number): void {
    if (entry.timer !== null) clearTimeout(entry.timer);
    entry.dueAt = this.deps.now() + delay;
    entry.timer = setTimeout(() => {
      entry.timer = null;
      void this.#run(entry);
    }, delay);
  }

  async #run(entry: Entry): Promise<void> {
    if (entry.leases.size === 0 || entry.controller !== null || entry.stopped) return;
    if (this.deps.hidden()) return;
    const controller = new AbortController();
    entry.controller = controller;
    const resource = entry.resource;
    resource.loading = true;
    try {
      const raw = await this.deps.fetch(resource.url, controller.signal);
      resource.data = entry.parse(raw);
      resource.error = null;
      resource.lastUpdated = this.deps.now();
      entry.failures = 0;
    } catch (e) {
      if (isAbort(e) || controller.signal.aborted) return;
      const error =
        e instanceof ApiError
          ? e
          : new ApiError('http', 0, 'bad_response', 'The response could not be read.', null);
      resource.error = error;
      entry.failures += 1;
      if (error.status === 401) entry.stopped = true;
    } finally {
      if (entry.controller === controller) {
        entry.controller = null;
        resource.loading = false;
      }
    }
    if (entry.leases.size === 0 || entry.stopped) return;
    const interval = resource.intervalMs;
    if (entry.failures === 0) this.#schedule(entry, interval);
    else {
      const delay = backoffDelay(
        { baseMs: interval, maxMs: Math.max(interval, MAX_BACKOFF_MS) },
        entry.failures - 1,
        this.deps.random(),
        resource.error?.retryAfterMs ?? null,
      );
      this.#schedule(entry, delay);
    }
  }
}

export const pool = new ResourcePool({
  fetch: (url, signal) => fetchJson(url, { signal }),
  now: () => Date.now(),
  random: () => Math.random(),
  hidden: () => typeof document !== 'undefined' && document.hidden,
});

if (typeof document !== 'undefined') {
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) pool.onVisible();
  });
}

export type ResourceRequest<P extends JsonPath> = { endpoint: P } & RequestArgs<P>;

export interface ResourceView<T> {
  readonly data: T | null;
  readonly error: ApiError | null;
  readonly loading: boolean;
  readonly lastUpdated: number | null;
  readonly stale: boolean;
  refresh(): void;
}

export function useResource<P extends JsonPath, T = JsonOf<P>>(
  request: () => ResourceRequest<P> | null,
  options: { everyMs: number; parse?: (raw: unknown) => T },
): ResourceView<T> {
  let lease = $state.raw<Lease<T> | null>(null);
  $effect(() => {
    const req = request();
    if (req === null) {
      lease = null;
      return;
    }
    const current = pool.acquire<T>(
      buildUrl(req.endpoint, req as { path?: object; query?: object }),
      options.everyMs,
      options.parse,
    );
    lease = current;
    return () => current.release();
  });
  return {
    get data() {
      return lease?.resource.data ?? null;
    },
    get error() {
      return lease?.resource.error ?? null;
    },
    get loading() {
      if (lease === null) return request() !== null;
      return lease.resource.loading && lease.resource.data === null;
    },
    get lastUpdated() {
      return lease?.resource.lastUpdated ?? null;
    },
    get stale() {
      return lease?.resource.stale ?? false;
    },
    refresh() {
      lease?.refresh();
    },
  };
}
