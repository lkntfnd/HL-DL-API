import { describe, expect, it } from 'vitest';
import type { PriceAlert } from '../api/price-alerts';
import {
  directionMark,
  distancePct,
  firedText,
  levelText,
  lineTitle,
  roundToStep,
} from './price-alerts';

const alert = (over: Partial<PriceAlert> = {}): PriceAlert => ({
  id: '0123456789abcdef',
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

describe('roundToStep', () => {
  it('rounds to the step of the price size', () => {
    expect(roundToStep(45_012.34)).toBe(45_012);
    expect(roundToStep(2_412.678)).toBe(2_412.7);
    expect(roundToStep(98.7654)).toBe(98.765);
    expect(roundToStep(2.51234)).toBe(2.5123);
    expect(roundToStep(0.012345678)).toBe(0.012346);
  });
});

describe('direction', () => {
  it('names the arrow and the word', () => {
    expect(directionMark('above')).toEqual({ arrow: '▲', word: 'above' });
    expect(directionMark('below')).toEqual({ arrow: '▼', word: 'below' });
  });

  it('titles a chart line with the arrow and the level', () => {
    expect(lineTitle(alert())).toBe('▲ 45,000');
    expect(lineTitle(alert({ direction: 'below', price: 0.5 }))).toBe('▼ 0.5');
  });
});

describe('levelText', () => {
  it('keeps fractions and drops padding zeros', () => {
    expect(levelText(45_012.5)).toBe('45,012.5');
    expect(levelText(45_000)).toBe('45,000');
  });
});

describe('distancePct', () => {
  it('is the signed percent of the mid', () => {
    expect(distancePct(45_000, 40_000)).toBe(12.5);
    expect(distancePct(36_000, 40_000)).toBe(-10);
  });

  it('is null without a usable mid', () => {
    expect(distancePct(45_000, null)).toBeNull();
    expect(distancePct(45_000, undefined)).toBeNull();
    expect(distancePct(45_000, 0)).toBeNull();
  });
});

describe('firedText', () => {
  it('matches the server message', () => {
    expect(firedText(alert(), 45_012.5)).toBe('BTC crossed above 45,000 (now 45,012.5)');
    expect(firedText(alert({ coin: 'xyz:TSLA', direction: 'below', price: 250 }), 249.9)).toBe(
      'xyz:TSLA crossed below 250 (now 249.9)',
    );
  });
});
