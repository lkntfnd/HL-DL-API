import { describe, expect, it } from 'vitest';
import { maxAbs, MEASURES, needsUptime, ranked, sortMovers, usesWindow } from './movers';

describe('window mapping', () => {
  it('needs server uptime only for short windows of windowed measures', () => {
    expect(needsUptime('change', '1h')).toBe(true);
    expect(needsUptime('volume', '5m')).toBe(true);
    expect(needsUptime('oi_change', '24h')).toBe(false);
    expect(needsUptime('funding', '5m')).toBe(false);
    expect(usesWindow('funding')).toBe(false);
  });
});

describe('measures', () => {
  it('formats each measure with its sign and unit', () => {
    expect(MEASURES.change.format(4.2)).toBe('+4.20%');
    expect(MEASURES.oi_change.format(-3.1)).toBe('−3.10%');
    expect(MEASURES.volume.format(2.5e9)).toBe('$2.50B');
    expect(MEASURES.funding.format(0.0000125)).toBe('+0.0013%');
    expect(MEASURES.volume.groups).toEqual(['HIGHEST VOLUME', 'LOWEST VOLUME']);
  });
});

describe('ranking', () => {
  const losers = ranked([
    { coin: 'DOGE', value: -3.1, mark: 0.41 },
    { coin: 'ADA', value: -1.2, mark: null },
    { coin: 'BTC', value: -0.5, mark: 100_000 },
  ]);

  it('keeps the server order as rank and sorts within a group', () => {
    expect(losers.map((r) => [r.coin, r.rank])).toEqual([
      ['DOGE', 1],
      ['ADA', 2],
      ['BTC', 3],
    ]);
    expect(sortMovers(losers, 'rank', 'desc').map((r) => r.coin)).toEqual(['BTC', 'ADA', 'DOGE']);
    expect(sortMovers(losers, 'coin', 'asc').map((r) => r.coin)).toEqual(['ADA', 'BTC', 'DOGE']);
    expect(sortMovers(losers, 'mark', 'desc').map((r) => r.coin)).toEqual(['BTC', 'DOGE', 'ADA']);
  });

  it('scales bars to the largest absolute value of both groups', () => {
    expect(maxAbs([{ coin: 'SOL', value: 2, mark: 1 }], losers)).toBe(3.1);
    expect(maxAbs()).toBe(0);
  });
});
