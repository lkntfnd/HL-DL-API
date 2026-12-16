import { describe, expect, it } from 'vitest';
import type { components } from '../../api/schema';
import {
  annualisedPct,
  inMarket,
  buildMatrix,
  formatRate,
  fundingStep,
  historyRange,
  parseHistory,
  sortMatrix,
  venuesOf,
} from './matrix';

type FundingRow = components['schemas']['FundingRow'];

function row(coin: string, hl: number | null, cex: Record<string, number>): FundingRow {
  return {
    coin,
    dex: '',
    funding_hourly: hl,
    funding_annualized_pct: hl === null ? null : hl * 876_000,
    predicted: Object.entries(cex).map(([venue, rate_hourly]) => ({
      venue,
      rate_hourly,
      rate: rate_hourly * 8,
      interval_hours: 8,
    })),
    predicted_updated: 1,
    updated: 1,
  };
}

const data = [
  row('BTC', 0.0000125, { binance: 0.0000125, bybit: 0.00001, hyperliquid: 0.00002 }),
  row('ETH', -0.00005, { binance: 0.00001, bybit: -0.00002 }),
  row('DOGE', 0.0001, { bybit: 0.00009 }),
  row('xyz:TSLA', 0.00003, {}),
  row('NEW', null, { okx: 0.0001 }),
];

describe('annualisation and units', () => {
  it('annualises an hourly fraction to percent a year', () => {
    expect(annualisedPct(0.0000125)).toBeCloseTo(10.95, 10);
    expect(formatRate(0.0000125, 'apr')).toBe('+10.95%');
    expect(formatRate(0.0000125, 'hourly')).toBe('+0.0013%');
    expect(formatRate(-0.00005, 'apr')).toBe('−43.80%');
    expect(formatRate(null, 'apr')).toBe('--');
  });

  it('colours by annualised funding on the diverging scale', () => {
    expect(fundingStep(0.0000125)).toBe(1);
    expect(fundingStep(-0.00005)).toBe(-3);
    expect(fundingStep(0.0002)).toBe(4);
    expect(fundingStep(0)).toBe(0);
    expect(fundingStep(null)).toBe(0);
  });
});

describe('buildMatrix', () => {
  it('lists Hyperliquid first, then known venues, then others', () => {
    expect(venuesOf(data)).toEqual(['hyperliquid', 'binance', 'bybit', 'okx']);
    expect(venuesOf([])).toEqual(['hyperliquid']);
  });

  it('prefers the current Hyperliquid rate over the predicted one', () => {
    const [btc] = buildMatrix(data);
    expect(btc?.rates).toEqual({ hyperliquid: 0.0000125, binance: 0.0000125, bybit: 0.00001 });
  });

  it('takes the spread against the CEX that differs most, keeping its sign', () => {
    const m = buildMatrix(data);
    const spread = Object.fromEntries(m.map((r) => [r.coin, r.spread]));
    expect(spread['BTC']?.venue).toBe('bybit');
    expect(spread['BTC']?.value).toBeCloseTo(0.0000025, 12);
    expect(spread['ETH']?.venue).toBe('binance');
    expect(spread['ETH']?.value).toBeCloseTo(-0.00006, 12);
    expect(spread['xyz:TSLA']).toBeNull();
    expect(spread['NEW']).toBeNull();
  });
});

describe('sortMatrix', () => {
  const m = buildMatrix(data);
  const coins = (key: string, dir: 'asc' | 'desc') => sortMatrix(m, key, dir).map((r) => r.coin);

  it('sorts by Hyperliquid funding, its size, the spread size and any venue', () => {
    expect(coins('v:hyperliquid', 'desc')).toEqual(['DOGE', 'xyz:TSLA', 'BTC', 'ETH', 'NEW']);
    expect(coins('abs', 'desc')).toEqual(['DOGE', 'ETH', 'xyz:TSLA', 'BTC', 'NEW']);
    expect(coins('spread', 'desc')).toEqual(['ETH', 'DOGE', 'BTC', 'NEW', 'xyz:TSLA']);
    expect(coins('v:binance', 'asc')).toEqual(['ETH', 'BTC', 'DOGE', 'NEW', 'xyz:TSLA']);
    expect(coins('coin', 'asc')).toEqual(['BTC', 'DOGE', 'ETH', 'NEW', 'xyz:TSLA']);
  });
});

describe('funding history', () => {
  it('parses upstream rows and drops malformed ones', () => {
    expect(
      parseHistory([
        { coin: 'BTC', fundingRate: '0.0000125', premium: '0.0001', time: 1000 },
        { coin: 'BTC', fundingRate: 'x', time: 2000 },
        { coin: 'BTC', fundingRate: '-0.00002', time: 3000 },
        null,
      ]),
    ).toEqual([
      { time: 1000, value: 0.0000125 },
      { time: 3000, value: -0.00002 },
    ]);
    expect(parseHistory({ error: 'no' })).toEqual([]);
  });

  it('asks for whole hours so the request is stable within the hour', () => {
    expect(historyRange(7, 1_765_890_100_000)).toEqual({
      start_time: 1_765_288_800_000,
      end_time: 1_765_893_600_000,
    });
  });
});

describe('inMarket', () => {
  it('splits crypto perps from HIP-3 markets by the dex prefix', () => {
    expect(['BTC', 'xyz:TSLA', 'ETH'].filter((c) => inMarket(c, 'crypto'))).toEqual(['BTC', 'ETH']);
    expect(['BTC', 'xyz:TSLA', 'ETH'].filter((c) => inMarket(c, 'hip3'))).toEqual(['xyz:TSLA']);
    expect(['BTC', 'xyz:TSLA'].filter((c) => inMarket(c, 'all'))).toEqual(['BTC', 'xyz:TSLA']);
  });
});
