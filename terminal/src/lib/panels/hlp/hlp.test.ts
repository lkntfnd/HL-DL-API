import { describe, expect, it } from 'vitest';
import { mergeFlips, roundHours, sideWord, sortNets, zPosition } from './hlp';

describe('roundHours', () => {
  it('rounds up to the look-back the server serves', () => {
    expect([1, 2, 6, 7, 24, 25, 72, 100, 168, 500].map(roundHours)).toEqual([
      1, 6, 6, 12, 24, 72, 72, 168, 168, 168,
    ]);
  });
});

describe('zPosition', () => {
  it('places z on a −3..+3 scale and flags values beyond it', () => {
    expect(zPosition(0)).toEqual({ fraction: 0.5, clipped: false });
    expect(zPosition(-1.5)).toEqual({ fraction: 0.25, clipped: false });
    expect(zPosition(3)).toEqual({ fraction: 1, clipped: false });
    expect(zPosition(-4.2)).toEqual({ fraction: 0, clipped: true });
  });
});

describe('net positions', () => {
  it('names the side of a signed delta', () => {
    expect(sideWord(-4.5e6)).toBe('SHORT');
    expect(sideWord(1)).toBe('LONG');
    expect(sideWord(0)).toBe('FLAT');
  });

  it('sorts coins by the size of the net position', () => {
    const nets = [
      { coin: 'BTC', size: -40, notional_usd: -4e6, strategies: 2 },
      { coin: 'ETH', size: 500, notional_usd: 2e6, strategies: 1 },
      { coin: 'SOL', size: -10_000, notional_usd: -6e6, strategies: 3 },
    ];
    expect(sortNets(nets, 'abs', 'desc').map((r) => r.coin)).toEqual(['SOL', 'BTC', 'ETH']);
    expect(sortNets(nets, 'notional', 'desc').map((r) => r.coin)).toEqual(['ETH', 'BTC', 'SOL']);
  });
});

describe('mergeFlips', () => {
  const flip = (time: number, to: number) => ({ time, from_delta_usd: -to, to_delta_usd: to });

  it('merges live flips into the fetched list, newest first, without duplicates', () => {
    const merged = mergeFlips([flip(30, 5)], [flip(20, -1), flip(30, 4), flip(10, 2)], 3);
    expect(merged.map((f) => [f.time, f.to_delta_usd])).toEqual([
      [30, 5],
      [20, -1],
      [10, 2],
    ]);
    expect(mergeFlips([], [flip(1, 1), flip(2, 1), flip(3, 1)], 2).map((f) => f.time)).toEqual([
      3, 2,
    ]);
  });
});
