import { untrack } from 'svelte';
import { ApiError, isAbort } from '../../api/client';
import {
  stream,
  TOPIC_OF_EVENT,
  type StreamEventMap,
  type StreamEventName,
} from '../../api/stream.svelte';
import { errorMessage } from '../frame';
import { learnIdentities, NO_IDENTITY, type Identity } from './wallet';

export interface FeedRow<E> {
  key: string;
  event: E;
  live: boolean;
  arrivedAt: number;
}

export interface Backfill<E> {
  events: readonly E[];
  identities: Iterable<readonly [string, Identity]>;
}

export interface FeedSpec<N extends StreamEventName, E> {
  events: readonly N[];
  fromStream: (name: N, data: StreamEventMap[N]) => E;
  backfill: (signal: AbortSignal) => Promise<Backfill<E>>;
  key: (event: E) => string;
  time: (event: E) => number;
  capacity: number;
  refreshMs: number;
  what: string;
}

export class LiveFeed<N extends StreamEventName, E> {
  rows = $state.raw<FeedRow<E>[]>([]);
  identities = $state.raw<ReadonlyMap<string, Identity>>(new Map());
  backfilling = $state(false);
  backfillError = $state<string | null>(null);
  backfilledAt = $state<number | null>(null);

  #users = 0;
  #queue: E[] = [];
  #frame: number | null = null;
  #keys = new Set<string>();
  #batchListeners = new Set<(rows: FeedRow<E>[]) => void>();
  #stop: (() => void) | null = null;
  #controller: AbortController | null = null;

  constructor(private readonly spec: FeedSpec<N, E>) {}

  identity(address: string | undefined): Identity {
    return address === undefined
      ? NO_IDENTITY
      : (this.identities.get(address.toLowerCase()) ?? NO_IDENTITY);
  }

  acquire(): () => void {
    if (this.#users++ === 0) this.#start();
    let released = false;
    return () => {
      if (released) return;
      released = true;
      if (--this.#users === 0) this.#halt();
    };
  }

  onBatch(listener: (rows: FeedRow<E>[]) => void): () => void {
    this.#batchListeners.add(listener);
    return () => this.#batchListeners.delete(listener);
  }

  #start(): void {
    const offs = this.spec.events.map((name) =>
      stream.on(name, (data) => this.#enqueue(this.spec.fromStream(name, data))),
    );
    const topics = this.spec.events.map((name) => TOPIC_OF_EVENT[name]);
    let openedAt: number | null = null;
    let filledOffline = false;
    // One backfill per stream connection that carries these events, and one if it fails to come up.
    const offStatus = $effect.root(() => {
      $effect(() => {
        const s = stream.status;
        untrack(() => {
          if (s.phase === 'open') {
            if (s.since === openedAt || !topics.every((t) => t === null || s.topics.includes(t)))
              return;
            openedAt = s.since;
            void this.#backfill();
          } else if ((s.phase === 'waiting' || s.phase === 'unauthorized') && !filledOffline) {
            filledOffline = true;
            void this.#backfill();
          }
        });
      });
    });
    const timer = setInterval(() => {
      if (stream.status.phase === 'open') void this.#backfill();
    }, this.spec.refreshMs);
    this.#stop = () => {
      for (const off of offs) off();
      offStatus();
      clearInterval(timer);
    };
  }

  #halt(): void {
    this.#stop?.();
    this.#stop = null;
    this.#controller?.abort();
    this.#controller = null;
    if (this.#frame !== null) cancelAnimationFrame(this.#frame);
    this.#frame = null;
    this.#queue = [];
  }

  async #backfill(): Promise<void> {
    this.#controller?.abort();
    const controller = new AbortController();
    this.#controller = controller;
    this.backfilling = true;
    try {
      const body = await this.spec.backfill(controller.signal);
      this.identities = learnIdentities(this.identities, body.identities);
      this.#merge(body.events, false);
      this.backfillError = null;
      this.backfilledAt = Date.now();
    } catch (e) {
      if (isAbort(e)) return;
      this.backfillError =
        e instanceof ApiError ? errorMessage(e) : `The ${this.spec.what} could not be read.`;
    } finally {
      if (this.#controller === controller) {
        this.#controller = null;
        this.backfilling = false;
      }
    }
  }

  #enqueue(event: E): void {
    this.#queue.push(event);
    if (this.#frame !== null) return;
    this.#frame = requestAnimationFrame(() => {
      this.#frame = null;
      const batch = this.#queue;
      this.#queue = [];
      const added = this.#merge(batch, true);
      if (added.length > 0) for (const listener of this.#batchListeners) listener(added);
    });
  }

  #merge(incoming: readonly E[], live: boolean): FeedRow<E>[] {
    const added: FeedRow<E>[] = [];
    const arrivedAt = Date.now();
    for (const event of incoming) {
      const key = this.spec.key(event);
      if (this.#keys.has(key)) continue;
      this.#keys.add(key);
      added.push({ key, event, live, arrivedAt });
    }
    if (added.length === 0) return added;
    const time = this.spec.time;
    const merged = [...added, ...this.rows].sort((a, b) => time(b.event) - time(a.event));
    const kept = merged.slice(0, this.spec.capacity);
    for (const row of merged.slice(this.spec.capacity)) this.#keys.delete(row.key);
    this.rows = kept;
    return added;
  }
}
