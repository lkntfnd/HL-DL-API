import { untrack } from 'svelte';
import { ApiError, get, isAbort } from '../../api/client';
import { stream } from '../../api/stream.svelte';
import { errorMessage } from '../frame';
import { mergeFills, type FillRow, type PolyTrade } from './tape';

const BACKFILL_LIMIT = 500;

class PolyFeed {
  rows = $state.raw<FillRow[]>([]);
  backfilling = $state(false);
  backfillError = $state<string | null>(null);
  backfilledAt = $state<number | null>(null);

  #users = 0;
  #queue: PolyTrade[] = [];
  #frame: number | null = null;
  #stop: (() => void) | null = null;
  #controller: AbortController | null = null;

  acquire(): () => void {
    if (this.#users++ === 0) this.#start();
    let released = false;
    return () => {
      if (released) return;
      released = true;
      if (--this.#users === 0) this.#halt();
    };
  }

  #start(): void {
    const offEvent = stream.on('poly_whale', (t) => this.#enqueue(t));
    const offStatus = $effect.root(() => {
      $effect(() => {
        if (stream.status.phase === 'open') untrack(() => void this.#backfill());
      });
    });
    this.#stop = () => {
      offEvent();
      offStatus();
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
      const body = await get(
        '/api/poly/whales',
        { query: { limit: BACKFILL_LIMIT } },
        { signal: controller.signal },
      );
      this.rows = mergeFills(this.rows, body.data, false, Date.now()).rows;
      this.backfillError = null;
      this.backfilledAt = Date.now();
    } catch (e) {
      if (isAbort(e)) return;
      this.backfillError =
        e instanceof ApiError ? errorMessage(e) : 'The Polymarket history could not be read.';
    } finally {
      if (this.#controller === controller) {
        this.#controller = null;
        this.backfilling = false;
      }
    }
  }

  #enqueue(t: PolyTrade): void {
    this.#queue.push(t);
    if (this.#frame !== null) return;
    this.#frame = requestAnimationFrame(() => {
      this.#frame = null;
      const batch = this.#queue;
      this.#queue = [];
      this.rows = mergeFills(this.rows, batch, true, Date.now()).rows;
    });
  }
}

export const polyFeed = new PolyFeed();
