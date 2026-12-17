import { untrack } from 'svelte';
import { errorMessage } from '../frame';
import { ApiError, get, isAbort } from '../../api/client';
import type { components } from '../../api/schema';
import { stream } from '../../api/stream.svelte';
import { BackfillGate } from '../_feeds/backfill-gate';

export type Liquidation = components['schemas']['Liquidation'];

export interface TapeRow {
  key: string;
  liq: Liquidation;
  live: boolean;
  arrivedAt: number;
}

export const FEED_CAPACITY = 1000;
const BACKFILL_LIMIT = 500;
const REFRESH_MS = 60_000;

function keyOf(l: Liquidation): string {
  return `${l.exchange}|${l.coin}|${l.time}|${l.side}|${l.px}|${l.sz}`;
}

class LiquidationFeed {
  rows = $state.raw<TapeRow[]>([]);
  backfilling = $state(false);
  backfillError = $state<string | null>(null);
  backfilledAt = $state<number | null>(null);

  #users = 0;
  #queue: Liquidation[] = [];
  #frame: number | null = null;
  #keys = new Set<string>();
  #batchListeners = new Set<(rows: TapeRow[]) => void>();
  #stop: (() => void) | null = null;
  #backfillController: AbortController | null = null;

  acquire(): () => void {
    if (this.#users++ === 0) this.#start();
    let released = false;
    return () => {
      if (released) return;
      released = true;
      if (--this.#users === 0) this.#halt();
    };
  }

  onBatch(listener: (rows: TapeRow[]) => void): () => void {
    this.#batchListeners.add(listener);
    return () => this.#batchListeners.delete(listener);
  }

  #start(): void {
    const offEvent = stream.on('liquidation', (liq) => this.#enqueue(liq));
    const gate = new BackfillGate(['liquidations']);
    const offStatus = $effect.root(() => {
      $effect(() => {
        const s = stream.status;
        untrack(() => {
          if (gate.shouldBackfill(s)) void this.#backfill();
        });
      });
    });
    const timer = setInterval(() => {
      if (stream.status.phase === 'open') void this.#backfill();
    }, REFRESH_MS);
    this.#stop = () => {
      offEvent();
      offStatus();
      clearInterval(timer);
    };
  }

  #halt(): void {
    this.#stop?.();
    this.#stop = null;
    this.#backfillController?.abort();
    this.#backfillController = null;
    if (this.#frame !== null) cancelAnimationFrame(this.#frame);
    this.#frame = null;
    this.#queue = [];
  }

  async #backfill(): Promise<void> {
    this.#backfillController?.abort();
    const controller = new AbortController();
    this.#backfillController = controller;
    this.backfilling = true;
    try {
      const body = await get(
        '/api/all_liquidations/{file}',
        { path: { file: '1h.json' }, query: { limit: BACKFILL_LIMIT } },
        { signal: controller.signal },
      );
      this.#merge(body.data, false);
      this.backfillError = null;
      this.backfilledAt = Date.now();
    } catch (e) {
      if (isAbort(e)) return;
      this.backfillError =
        e instanceof ApiError ? errorMessage(e) : 'The liquidation history could not be read.';
    } finally {
      if (this.#backfillController === controller) {
        this.#backfillController = null;
        this.backfilling = false;
      }
    }
  }

  #enqueue(liq: Liquidation): void {
    this.#queue.push(liq);
    if (this.#frame === null) {
      this.#frame = requestAnimationFrame(() => {
        this.#frame = null;
        const batch = this.#queue;
        this.#queue = [];
        const added = this.#merge(batch, true);
        if (added.length > 0) for (const listener of this.#batchListeners) listener(added);
      });
    }
  }

  #merge(incoming: readonly Liquidation[], live: boolean): TapeRow[] {
    const added: TapeRow[] = [];
    const arrivedAt = Date.now();
    for (const liq of incoming) {
      const key = keyOf(liq);
      if (this.#keys.has(key)) continue;
      this.#keys.add(key);
      added.push({ key, liq, live, arrivedAt });
    }
    if (added.length === 0) return added;
    const merged = [...added, ...this.rows].sort((a, b) => b.liq.time - a.liq.time);
    const kept = merged.slice(0, FEED_CAPACITY);
    for (const row of merged.slice(FEED_CAPACITY)) this.#keys.delete(row.key);
    this.rows = kept;
    return added;
  }
}

export const liquidationFeed = new LiquidationFeed();
