import { ApiError, authHeaders, buildUrl, errorFromResponse, notifyUnauthorized } from './client';
import type { components, operations } from './schema';
import { SseParser } from './sse';
import { backoffDelay, RateMeter } from './backoff';
import type { PriceAlert } from './price-alerts';

type S = components['schemas'];

export type Topic = NonNullable<
  NonNullable<operations['streamEvents']['parameters']['query']>['topics']
>[number];

export interface StreamEventMap {
  liquidation: S['Liquidation'];
  whale_trade: S['Trade'];
  large_trade: S['Trade'];
  poly_whale: S['PolyTrade'];
  position_change: S['PositionChange'];
  hlp_flip: S['HlpFlip'];
  mids: { time: number; mids: Record<string, number> };
  news: S['NewsItem'];
  x_post: S['XPost'];
  price_alert: { alert: PriceAlert; px: number; time: number };
  price_alerts_changed: { time: number };
  lagged: { skipped: number };
}

export type StreamEventName = keyof StreamEventMap;

export const TOPIC_OF_EVENT: { readonly [E in StreamEventName]: Topic | null } = {
  liquidation: 'liquidations',
  whale_trade: 'whales',
  large_trade: 'large_trades',
  poly_whale: 'poly',
  position_change: 'positions',
  hlp_flip: 'hlp',
  mids: 'mids',
  news: 'news',
  x_post: 'x',
  price_alert: 'price_alerts',
  price_alerts_changed: 'price_alerts',
  lagged: null,
};

export type StreamStatus =
  | { phase: 'idle' }
  | { phase: 'connecting'; attempt: number }
  | { phase: 'open'; since: number; topics: readonly Topic[] }
  | { phase: 'waiting'; until: number; attempt: number; reason: string }
  | { phase: 'unauthorized'; message: string };

type Handler<E extends StreamEventName> = (data: StreamEventMap[E]) => void;

const POLICY = { baseMs: 1_000, maxMs: 30_000 };
const TOPIC_DEBOUNCE_MS = 250;
const SILENCE_LIMIT_MS = 45_000;
/** One id per tab: the server lets a tab's new stream take over its old one's slot at once. */
const CLIENT_ID = crypto.randomUUID().replaceAll('-', '');

export class StreamHub {
  status = $state.raw<StreamStatus>({ phase: 'idle' });
  eventsPerSecond = $state(0);
  lastEventAt = $state<number | null>(null);
  skipped = $state(0);

  #handlers = new Map<StreamEventName, Set<Handler<never>>>();
  #enabled = false;
  #connectedTopics = '';
  #controller: AbortController | null = null;
  #reconcileTimer: ReturnType<typeof setTimeout> | null = null;
  #retryTimer: ReturnType<typeof setTimeout> | null = null;
  #rateTimer: ReturnType<typeof setInterval> | null = null;
  #meter = new RateMeter(5);
  #attempt = 0;

  on<E extends StreamEventName>(event: E, handler: Handler<E>): () => void {
    let set = this.#handlers.get(event);
    if (!set) this.#handlers.set(event, (set = new Set()));
    set.add(handler as Handler<never>);
    this.#scheduleReconcile();
    return () => {
      set.delete(handler as Handler<never>);
      if (set.size === 0) this.#handlers.delete(event);
      this.#scheduleReconcile();
    };
  }

  setEnabled(enabled: boolean): void {
    this.#enabled = enabled;
    this.#attempt = 0;
    this.#teardown();
    this.status = { phase: 'idle' };
    if (enabled) this.#scheduleReconcile();
  }

  topics(): Topic[] {
    const topics = new Set<Topic>();
    for (const event of this.#handlers.keys()) {
      const topic = TOPIC_OF_EVENT[event];
      if (topic) topics.add(topic);
    }
    return [...topics].sort();
  }

  #scheduleReconcile(): void {
    if (this.#reconcileTimer !== null) clearTimeout(this.#reconcileTimer);
    this.#reconcileTimer = setTimeout(() => {
      this.#reconcileTimer = null;
      this.#reconcile();
    }, TOPIC_DEBOUNCE_MS);
  }

  #reconcile(): void {
    if (!this.#enabled || this.status.phase === 'unauthorized') return;
    const topics = this.topics();
    const key = topics.join(',');
    const active = this.#controller !== null || this.#retryTimer !== null;
    if (active && key === this.#connectedTopics) return;
    this.#teardown();
    if (topics.length === 0) {
      this.status = { phase: 'idle' };
      return;
    }
    this.#attempt = 0;
    void this.#connect(topics);
  }

  #teardown(): void {
    this.#controller?.abort();
    this.#controller = null;
    if (this.#retryTimer !== null) clearTimeout(this.#retryTimer);
    this.#retryTimer = null;
    if (this.#rateTimer !== null) clearInterval(this.#rateTimer);
    this.#rateTimer = null;
    this.eventsPerSecond = 0;
  }

  async #connect(topics: Topic[]): Promise<void> {
    const controller = new AbortController();
    this.#controller = controller;
    this.#connectedTopics = topics.join(',');
    this.status = { phase: 'connecting', attempt: this.#attempt };
    let silenceTimer: ReturnType<typeof setTimeout> | null = null;
    const resetSilence = () => {
      if (silenceTimer !== null) clearTimeout(silenceTimer);
      silenceTimer = setTimeout(() => controller.abort(), SILENCE_LIMIT_MS);
    };
    let failure: { reason: string; retryAfterMs: number | null } = {
      reason: 'The stream ended.',
      retryAfterMs: null,
    };
    try {
      resetSilence();
      const response = await fetch(
        buildUrl('/api/stream', { query: { topics, client: CLIENT_ID } }),
        {
          headers: { Accept: 'text/event-stream', ...authHeaders() },
          signal: controller.signal,
          credentials: 'omit',
          cache: 'no-store',
        },
      );
      if (!response.ok || !response.body) {
        const error = await errorFromResponse(response);
        if (response.status === 401) {
          this.#unauthorized(error);
          return;
        }
        failure = { reason: error.message, retryAfterMs: error.retryAfterMs };
      } else {
        this.status = { phase: 'open', since: Date.now(), topics };
        this.#startRate();
        await this.#read(response.body, controller, resetSilence);
        if (controller.signal.aborted)
          failure = { reason: 'No data for 45 s.', retryAfterMs: null };
      }
    } catch (e) {
      if (e instanceof ApiError) failure = { reason: e.message, retryAfterMs: e.retryAfterMs };
      else if (controller.signal.aborted && this.#controller !== controller) return;
      else if (controller.signal.aborted)
        failure = { reason: 'No data for 45 s.', retryAfterMs: null };
      else failure = { reason: 'The server could not be reached.', retryAfterMs: null };
    } finally {
      if (silenceTimer !== null) clearTimeout(silenceTimer);
    }
    if (this.#controller !== controller) return;
    this.#controller = null;
    this.#retry(failure.reason, failure.retryAfterMs);
  }

  async #read(
    body: ReadableStream<Uint8Array>,
    controller: AbortController,
    onActivity: () => void,
  ): Promise<void> {
    const parser = new SseParser();
    const reader = body.getReader();
    const abort = () => void reader.cancel().catch(() => undefined);
    controller.signal.addEventListener('abort', abort, { once: true });
    try {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        onActivity();
        this.#attempt = 0;
        for (const message of parser.push(value)) this.#dispatch(message.event, message.data);
      }
    } finally {
      controller.signal.removeEventListener('abort', abort);
    }
  }

  #dispatch(event: string, raw: string): void {
    const handlers = this.#handlers.get(event as StreamEventName);
    let data: unknown;
    try {
      data = JSON.parse(raw);
    } catch {
      return;
    }
    if (typeof data !== 'object' || data === null) return;
    const now = Date.now();
    this.#meter.add(now);
    this.lastEventAt = now;
    if (event === 'lagged') {
      const skipped = (data as { skipped?: unknown }).skipped;
      if (typeof skipped === 'number') this.skipped += skipped;
    }
    if (!handlers) return;
    for (const handler of handlers) {
      try {
        (handler as Handler<StreamEventName>)(data as StreamEventMap[StreamEventName]);
      } catch (e) {
        console.error(`stream handler for ${event} failed`, e);
      }
    }
  }

  #startRate(): void {
    if (this.#rateTimer !== null) clearInterval(this.#rateTimer);
    this.#rateTimer = setInterval(() => {
      this.eventsPerSecond = this.#meter.perSecond(Date.now());
    }, 1000);
  }

  #retry(reason: string, retryAfterMs: number | null): void {
    if (this.#rateTimer !== null) clearInterval(this.#rateTimer);
    this.#rateTimer = null;
    this.eventsPerSecond = 0;
    const delay = backoffDelay(POLICY, this.#attempt, Math.random(), retryAfterMs);
    const attempt = this.#attempt++;
    this.status = { phase: 'waiting', until: Date.now() + delay, attempt, reason };
    this.#retryTimer = setTimeout(() => {
      this.#retryTimer = null;
      const topics = this.topics();
      if (topics.length === 0) this.status = { phase: 'idle' };
      else void this.#connect(topics);
    }, delay);
  }

  #unauthorized(error: ApiError): void {
    this.#controller = null;
    this.status = { phase: 'unauthorized', message: error.message };
    notifyUnauthorized(error);
  }
}

export const stream = new StreamHub();
