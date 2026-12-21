import {
  createPriceAlert,
  deletePriceAlert,
  explainPriceAlertError,
  listPriceAlerts,
  patchPriceAlert,
  type NewPriceAlert,
  type PriceAlert,
  type PriceAlertList,
  type PriceAlertPatch,
  type PriceAlertsReason,
} from '../api/price-alerts';
import { stream } from '../api/stream.svelte';

export interface PriceAlertApi {
  list(): Promise<PriceAlertList>;
  create(input: NewPriceAlert): Promise<PriceAlert>;
  patch(id: string, patch: PriceAlertPatch): Promise<PriceAlert>;
  remove(id: string): Promise<void>;
}

/** `lagged` means the stream skipped events, maybe a change, so the list is fetched again. */
export type PriceAlertRefetchEvent = 'price_alerts_changed' | 'lagged';

export interface PriceAlertEvents {
  on(event: PriceAlertRefetchEvent, handler: () => void): () => void;
}

const liveApi: PriceAlertApi = {
  list: listPriceAlerts,
  create: createPriceAlert,
  patch: patchPriceAlert,
  remove: deletePriceAlert,
};

const liveEvents: PriceAlertEvents = {
  on: (event, handler) => stream.on(event, handler),
};

export type PriceAlertLoad = 'loading' | 'ready' | 'failed';

export class PriceAlertStore {
  alerts = $state.raw<PriceAlert[]>([]);
  enabled = $state(true);
  editable = $state(false);
  reason = $state.raw<PriceAlertsReason>(null);
  load = $state<PriceAlertLoad>('loading');
  error = $state('');

  #api: PriceAlertApi;
  #events: PriceAlertEvents;
  #inflight = false;
  #again = false;
  #users = 0;
  #stop: (() => void) | null = null;

  constructor(api: PriceAlertApi = liveApi, events: PriceAlertEvents = liveEvents) {
    this.#api = api;
    this.#events = events;
  }

  /** Loads the list and keeps it fresh until the returned function is called. */
  start(): () => void {
    if (this.#users++ === 0) {
      const refetch = () => void this.refresh();
      const stops = [
        this.#events.on('price_alerts_changed', refetch),
        this.#events.on('lagged', refetch),
      ];
      this.#stop = () => stops.forEach((stop) => stop());
      void this.refresh();
    }
    let stopped = false;
    return () => {
      if (stopped) return;
      stopped = true;
      if (--this.#users === 0) {
        this.#stop?.();
        this.#stop = null;
        this.alerts = [];
        this.editable = false;
        this.reason = null;
        this.load = 'loading';
      }
    };
  }

  async refresh(): Promise<void> {
    if (this.#inflight) {
      this.#again = true;
      return;
    }
    this.#inflight = true;
    try {
      do {
        this.#again = false;
        try {
          const list = await this.#api.list();
          this.alerts = list.alerts;
          this.enabled = list.enabled;
          this.editable = list.editable && list.enabled;
          this.reason = list.reason;
          this.load = 'ready';
          this.error = '';
        } catch (e) {
          if (this.load !== 'ready') this.load = 'failed';
          this.error = explainPriceAlertError(e);
        }
      } while (this.#again);
    } finally {
      this.#inflight = false;
    }
  }

  async create(input: NewPriceAlert): Promise<PriceAlert> {
    const alert = await this.#api.create(input);
    this.alerts = [alert, ...this.alerts.filter((a) => a.id !== alert.id)];
    return alert;
  }

  async update(id: string, patch: PriceAlertPatch): Promise<PriceAlert> {
    const alert = await this.#api.patch(id, patch);
    this.alerts = this.alerts.map((a) => (a.id === alert.id ? alert : a));
    return alert;
  }

  async remove(id: string): Promise<void> {
    await this.#api.remove(id);
    this.alerts = this.alerts.filter((a) => a.id !== id);
  }
}

export const priceAlerts = new PriceAlertStore();
