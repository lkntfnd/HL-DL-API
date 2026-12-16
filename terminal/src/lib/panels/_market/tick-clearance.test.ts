import { describe, expect, it } from 'vitest';
import { collidingTicks } from './tick-clearance';

describe('tick clearance', () => {
  it('blanks the ticks an 11 px last-value label at y 47 would touch or nearly touch', () => {
    expect(collidingTicks([20, 31, 32, 47, 62, 63], 47, 11)).toEqual([32, 47, 62]);
  });

  it('keeps every tick when the label sits midway between them', () => {
    expect(collidingTicks([0, 32, 64], 16, 11)).toEqual([]);
  });
});
