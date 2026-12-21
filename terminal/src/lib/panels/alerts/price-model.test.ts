import { describe, expect, it } from 'vitest';
import type { PriceAlert } from '../../api/price-alerts';
import { distanceOf, parsePriceInput, sortAlerts } from './price-model';

const alert = (over: Partial<PriceAlert>): PriceAlert => ({
  id: 'a',
  coin: 'BTC',
  price: 45_000,
  direction: 'above',
  note: null,
  channels: [],
  state: 'armed',
  created_ms: 1_000,
  armed_ms: 1_000,
  triggered_ms: null,
  triggered_px: null,
  ...over,
});

describe('distanceOf', () => {
  it('is the percent of the mid for an armed alert', () => {
    expect(distanceOf(alert({ price: 45_000 }), { BTC: 40_000 })).toBe(12.5);
    expect(distanceOf(alert({ price: 36_000, direction: 'below' }), { BTC: 40_000 })).toBe(-10);
  });

  it('is null without a mid or once triggered', () => {
    expect(distanceOf(alert({}), {})).toBeNull();
    expect(distanceOf(alert({ state: 'triggered' }), { BTC: 40_000 })).toBeNull();
  });
});

describe('sortAlerts', () => {
  const rows = [
    alert({ id: 'a', coin: 'ETH', price: 3_000, created_ms: 1 }),
    alert({ id: 'b', coin: 'BTC', price: 45_000, created_ms: 3 }),
    alert({ id: 'c', coin: 'SOL', price: 100, created_ms: 2, state: 'triggered', triggered_ms: 9 }),
  ];
  const ids = (key: Parameters<typeof sortAlerts>[1], dir: 'asc' | 'desc') =>
    sortAlerts(rows, key, dir, { BTC: 40_000, ETH: 2_400 }).map((r) => r.id);

  it('sorts by coin, price and time', () => {
    expect(ids('coin', 'asc')).toEqual(['b', 'a', 'c']);
    expect(ids('price', 'desc')).toEqual(['b', 'a', 'c']);
    expect(ids('time', 'desc')).toEqual(['c', 'b', 'a']);
  });

  it('sorts by absolute distance and leaves rows without one last', () => {
    expect(ids('distance', 'asc')).toEqual(['b', 'a', 'c']);
    expect(ids('distance', 'desc')).toEqual(['a', 'b', 'c']);
  });
});

describe('parsePriceInput', () => {
  it('accepts plain, comma and fractional prices', () => {
    expect(parsePriceInput('45000')).toBe(45_000);
    expect(parsePriceInput(' 45,012.5 ')).toBe(45_012.5);
    expect(parsePriceInput('.25')).toBe(0.25);
  });

  it('refuses zero, signs, text and empty input', () => {
    for (const bad of ['', '0', '-5', '1e5', 'abc', '1.2.3'])
      expect(parsePriceInput(bad)).toBeNull();
  });
});
