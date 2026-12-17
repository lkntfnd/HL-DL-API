import { describe, expect, it } from 'vitest';
import { applyMid, candleStart, parseCandles, pollMs, type Candle } from './candles';
import { heatBands } from './liqmap';
import { buildMarkers, markerPx, markerSize } from './markers';

describe('candle transforms', () => {
  it('parses upstream candles into sorted numeric bars, last duplicate wins', () => {
    const raw = [
      { t: 120_000, T: 179_999, o: '1.5', h: '2', l: '1.4', c: '1.9', v: '3', n: 2 },
      { t: 60_000, o: '1', h: '2', l: '0.5', c: '1.5', v: '9' },
      { t: 60_000, o: '1', h: '2', l: '0.5', c: '1.5', v: '10' },
      { t: 'later', o: '1', h: '1', l: '1', c: '1', v: '1' },
      null,
    ];
    expect(parseCandles(raw)).toEqual([
      { time: 60, open: 1, high: 2, low: 0.5, close: 1.5, volume: 10 },
      { time: 120, open: 1.5, high: 2, low: 1.4, close: 1.9, volume: 3 },
    ]);
  });

  it('refuses a body that is not a list', () => {
    expect(() => parseCandles({ error: 'x' })).toThrow('expected an array');
  });

  const last = { time: 60, open: 1, high: 2, low: 0.5, close: 1.5, volume: 10 } as Candle;

  it('moves the close of the open candle to the live mid', () => {
    expect(applyMid(last, 2.5, 61_000, 60_000)).toEqual({
      time: 60,
      open: 1,
      high: 2.5,
      low: 0.5,
      close: 2.5,
      volume: 10,
    });
  });

  it('opens the next candle at the previous close once the interval rolls over', () => {
    expect(applyMid(last, 1.2, 125_000, 60_000)).toEqual({
      time: 120,
      open: 1.5,
      high: 1.5,
      low: 1.2,
      close: 1.2,
      volume: 0,
    });
  });

  it('ignores mids older than the last candle and empty prices', () => {
    expect(applyMid(last, 2, 30_000, 60_000)).toBeNull();
    expect(applyMid(last, 0, 61_000, 60_000)).toBeNull();
    expect(applyMid(undefined, 2, 61_000, 60_000)).toBeNull();
  });

  it('anchors the range on an interval boundary and polls no faster than a minute', () => {
    expect(candleStart('1h', 1_765_890_123_456)).toBe(1_763_298_000_000);
    expect(pollMs('1m')).toBe(60_000);
    expect(pollMs('15m')).toBe(300_000);
  });
});

describe('chart markers', () => {
  const colors = { up: 'U', down: 'D', amber: 'A' };
  const events = [
    { kind: 'liq', side: 'long', notional: 20_000, time: 61_000 },
    { kind: 'liq', side: 'long', notional: 30_000, time: 119_000 },
    { kind: 'whale', side: 'buy', notional: 2_000_000, time: 130_000 },
    { kind: 'liq', side: 'short', notional: 1_000_000, time: 125_000 },
    { kind: 'whale', side: 'sell', notional: 400_000, time: 181_000 },
    { kind: 'liq', side: 'long', notional: 90_000, time: 300_000 },
    { kind: 'liq', side: 'short', notional: 90_000, time: 1_000 },
  ] as const;

  const bars = [
    { time: 60, high: 10, low: 5 },
    { time: 120, high: 12, low: 6 },
    { time: 180, high: 11, low: 4 },
    { time: 240, high: 20, low: 3 },
  ];
  const wide = { spacing: 40, labelMinUsd: 0, labelPx: 40 };

  it('merges each side of a bar into one marker led by its largest print', () => {
    const plan = buildMarkers(events, 60_000, bars, colors, wide);
    expect(plan.markers).toEqual([
      {
        id: '60|atPriceTop',
        time: 60,
        position: 'atPriceTop',
        price: 10,
        shape: 'arrowDown',
        color: 'D',
        text: 'L $50.0K',
        size: 0.8,
      },
      {
        id: '120|atPriceBottom',
        time: 120,
        position: 'atPriceBottom',
        price: 6,
        shape: 'circle',
        color: 'A',
        text: '+$2.00M',
        size: 1.3,
      },
      {
        id: '180|atPriceTop',
        time: 180,
        position: 'atPriceTop',
        price: 11,
        shape: 'square',
        color: 'A',
        text: '−$400K',
        size: 1.1,
      },
    ]);
    expect(plan.totals.get(120)).toEqual({
      'liq-long': 0,
      'liq-short': 1_000_000,
      'whale-buy': 2_000_000,
      'whale-sell': 0,
    });
  });

  it('keeps the larger of two touching markers and lifts it clear of every candle it spans', () => {
    const crowded = [
      { kind: 'whale', side: 'sell', notional: 45_000, time: 121_000 },
      { kind: 'whale', side: 'sell', notional: 400_000, time: 181_000 },
      { kind: 'liq', side: 'short', notional: 90_000, time: 125_000 },
    ] as const;
    const plan = buildMarkers(crowded, 60_000, bars, colors, {
      spacing: 6,
      labelMinUsd: 0,
      labelPx: 64,
    });
    expect(plan.markers.map((m) => [m.time, m.position, m.price, m.text])).toEqual([
      [120, 'atPriceBottom', 4, ''],
      [180, 'atPriceTop', 20, ''],
    ]);
    expect(plan.totals.get(120)?.['whale-sell']).toBe(45_000);
  });

  it('labels the largest prints first, keeps labels apart and off the newest bars', () => {
    const flat = Array.from({ length: 8 }, (_, i) => ({ time: 60 * (i + 1), high: 10, low: 5 }));
    const crowded = [
      { kind: 'liq', side: 'long', notional: 50_000, time: 61_000 },
      { kind: 'whale', side: 'sell', notional: 400_000, time: 121_000 },
      { kind: 'whale', side: 'buy', notional: 2_000_000, time: 130_000 },
      { kind: 'whale', side: 'sell', notional: 45_000, time: 181_000 },
      { kind: 'whale', side: 'sell', notional: 1_000_000, time: 241_000 },
      { kind: 'liq', side: 'long', notional: 90_000, time: 421_000 },
    ] as const;
    const plan = buildMarkers(crowded, 60_000, flat, colors, {
      spacing: 10,
      labelMinUsd: 40_000,
      labelPx: 30,
    });
    expect(plan.markers.map((m) => [m.time, m.position, m.text])).toEqual([
      [120, 'atPriceTop', ''],
      [120, 'atPriceBottom', '+$2.00M'],
      [240, 'atPriceTop', '−$1.00M'],
      [420, 'atPriceTop', ''],
    ]);
  });

  it('drops labels below the notional threshold', () => {
    const plan = buildMarkers(events, 60_000, bars, colors, { ...wide, labelMinUsd: 1_000_000 });
    expect(plan.markers.map((m) => m.text)).toEqual(['', '+$2.00M', '']);
  });

  it('draws nothing without candles', () => {
    expect(buildMarkers(events, 60_000, [], colors, wide).markers).toEqual([]);
  });

  it.each([
    [6, 1, 14],
    [40, 1.5, 47],
  ])('spacing %s px, size %s -> marker %s px wide', (spacing, size, px) => {
    expect(markerPx(spacing, size)).toBe(px);
  });

  it.each([
    [5_000, 0.6],
    [10_000, 0.6],
    [316_228, 1.1],
    [20_000_000, 1.5],
  ])('%s USD -> marker size %s', (usd, size) => {
    expect(markerSize(usd)).toBe(size);
  });
});

describe('liquidation heat bands', () => {
  it('keys each non-empty band to a heat step of the largest band', () => {
    const level = (low: number, long: number, short: number) => ({
      price_low: low,
      price_high: low + 10,
      long_usd: long,
      short_usd: short,
      positions: 1,
    });
    const { bands, scale } = heatBands([
      level(90, 1_000_000, 0),
      level(100, 0, 0),
      level(110, 60_000, 40_000),
      level(120, 0, 500),
      level(130, 24_999, 0),
      level(140, 15_000, 10_000),
    ]);
    expect(scale.max).toBe(1_000_000);
    expect(bands).toEqual([
      { low: 90, high: 100, step: 6 },
      { low: 110, high: 120, step: 4 },
      { low: 140, high: 150, step: 3 },
    ]);
  });
});
