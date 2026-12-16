import { describe, expect, it } from 'vitest';
import { fitStep, stepsOf } from './fit';

describe('priority fitting', () => {
  it('takes the lowest step at which the row stops overflowing', () => {
    expect(fitStep([1, 2, 3], (step) => step < 2)).toBe(2);
    expect(fitStep([1, 2, 3], () => false)).toBe(0);
  });

  it('stays at the last step when even that overflows', () => {
    expect(fitStep([1, 2, 3], () => true)).toBe(3);
    expect(fitStep([], () => true)).toBe(0);
  });

  it('reads positive steps from data attributes, once each, in order', () => {
    expect(stepsOf(['2', undefined, '1', '2', 'x', '0', '', '1.5'])).toEqual([1, 1.5, 2]);
  });
});
