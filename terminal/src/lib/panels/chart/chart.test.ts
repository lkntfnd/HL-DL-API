import { describe, expect, it } from 'vitest';
import { applyMid, candleStart, parseCandles, pollMs, type Candle } from './candles';
import { heatBands } from './liqmap';
import { buildMarkers, markerSize } from './markers';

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

  const wide = { minUsd: 0, gapBars: 1 };

  it('merges each side of a bar into one marker led by its largest print', () => {
    const plan = buildMarkers(events, 60_000, { first: 60, last: 240 }, colors, wide);
    expect(plan.markers).toEqual([
      {
        id: '60|aboveBar',
        time: 60,
        position: 'aboveBar',
        shape: 'arrowDown',
        color: 'D',
        text: 'L $50.0K',
        size: 0.8,
      },
      {
        id: '120|belowBar',
        time: 120,
        position: 'belowBar',
        shape: 'circle',
        color: 'A',
        text: '+$2.00M',
        size: 1.3,
      },
      {
        id: '180|aboveBar',
        time: 180,
        position: 'aboveBar',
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

  it('labels the largest prints first, keeps labels apart and off the newest bars', () => {
    const crowded = [
      ...events,
      { kind: 'whale', side: 'sell', notional: 45_000, time: 121_000 },
    ] as const;
    const plan = buildMarkers(crowded, 60_000, { first: 60, last: 240 }, colors, {
      minUsd: 40_000,
      gapBars: 2,
    });
    expect(plan.markers.map((m) => [m.time, m.position, m.text])).toEqual([
      [60, 'aboveBar', 'L $50.0K'],
      [120, 'aboveBar', ''],
      [120, 'belowBar', '+$2.00M'],
      [180, 'aboveBar', ''],
    ]);
  });

  it('drops labels below the notional threshold', () => {
    const plan = buildMarkers(events, 60_000, { first: 60, last: 240 }, colors, {
      minUsd: 1_000_000,
      gapBars: 1,
    });
    expect(plan.markers.map((m) => m.text)).toEqual(['', '+$2.00M', '']);
  });

  it('draws nothing without candles', () => {
    expect(buildMarkers(events, 60_000, null, colors, wide).markers).toEqual([]);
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
    ]);
    expect(scale.max).toBe(1_000_000);
    expect(bands).toEqual([
      { low: 90, high: 100, step: 6 },
      { low: 110, high: 120, step: 4 },
      { low: 120, high: 130, step: 1 },
    ]);
  });
});
