import { describe, expect, it } from 'vitest';
import type { PriceAlert, PriceAlertList } from '../api/price-alerts';
import { PriceAlertStore, type PriceAlertApi } from './price-alerts.svelte';

const make = (id: string, over: Partial<PriceAlert> = {}): PriceAlert => ({
  id,
  coin: 'BTC',
  price: 45_000,
  direction: 'above',
  note: null,
  channels: [],
  state: 'armed',
  created_ms: 1,
  armed_ms: 1,
  triggered_ms: null,
  triggered_px: null,
  ...over,
});

function fixture(initial: PriceAlert[]) {
  let alerts = initial;
  let listCalls = 0;
  let notify: () => void = () => undefined;
  let subscribed = 0;
  const api: PriceAlertApi = {
    list: async (): Promise<PriceAlertList> => {
      listCalls++;
      return { enabled: true, editable: true, reason: null, alerts };
    },
    create: async (input) => make('new', { coin: input.coin, price: input.price }),
    patch: async (id, patch) => make(id, { price: patch.price ?? 1 }),
    remove: async () => undefined,
  };
  const events = {
    on: (_event: 'price_alerts_changed', handler: () => void) => {
      notify = handler;
      subscribed++;
      return () => {
        subscribed--;
      };
    },
  };
  return {
    store: new PriceAlertStore(api, events),
    set: (next: PriceAlert[]) => (alerts = next),
    emit: () => notify(),
    calls: () => listCalls,
    subscribed: () => subscribed,
  };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe('PriceAlertStore', () => {
  it('loads once on start and again on each change event', async () => {
    const f = fixture([make('a')]);
    const stop = f.store.start();
    await settle();
    expect(f.calls()).toBe(1);
    expect(f.store.load).toBe('ready');
    expect(f.store.editable).toBe(true);
    expect(f.store.alerts.map((a) => a.id)).toEqual(['a']);

    f.set([make('b'), make('a')]);
    f.emit();
    await settle();
    expect(f.calls()).toBe(2);
    expect(f.store.alerts.map((a) => a.id)).toEqual(['b', 'a']);
    stop();
    expect(f.subscribed()).toBe(0);
  });

  it('runs one more fetch when events arrive during a fetch', async () => {
    const f = fixture([make('a')]);
    f.store.start();
    f.emit();
    f.emit();
    await settle();
    expect(f.calls()).toBe(2);
  });

  it('applies create, update and remove locally', async () => {
    const f = fixture([make('a')]);
    f.store.start();
    await settle();
    await f.store.create({ coin: 'ETH', price: 3_000 });
    expect(f.store.alerts.map((a) => a.id)).toEqual(['new', 'a']);
    await f.store.update('a', { price: 46_000 });
    expect(f.store.alerts.find((a) => a.id === 'a')?.price).toBe(46_000);
    await f.store.remove('new');
    expect(f.store.alerts.map((a) => a.id)).toEqual(['a']);
  });

  it('subscribes once for several users', () => {
    const f = fixture([]);
    const one = f.store.start();
    const two = f.store.start();
    expect(f.subscribed()).toBe(1);
    one();
    expect(f.subscribed()).toBe(1);
    two();
    expect(f.subscribed()).toBe(0);
  });
});
