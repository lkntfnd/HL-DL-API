import { describe, expect, it } from 'vitest';
import { barWidth, indexAtY, labelEvery, priceY, rowSpan } from './scale';

describe('liquidation map scale', () => {
  const plot = { top: 10, height: 80 };

  it('draws the lowest band at the bottom', () => {
    expect(rowSpan(0, 8, plot)).toEqual({ y: 80, h: 10 });
    expect(rowSpan(7, 8, plot)).toEqual({ y: 10, h: 10 });
  });

  it('maps a pointer position back to its band', () => {
    expect(indexAtY(15, 8, plot)).toBe(7);
    expect(indexAtY(85, 8, plot)).toBe(0);
    expect(indexAtY(5, 8, plot)).toBe(-1);
    expect(indexAtY(90, 8, plot)).toBe(-1);
  });

  it('places a price on the vertical axis', () => {
    expect(priceY(100, 98, 102, plot)).toBe(50);
    expect(priceY(102, 98, 102, plot)).toBe(10);
  });

  it('sizes bars against the larger side', () => {
    expect(barWidth(500, 2000, 100)).toBe(25);
    expect(barWidth(500, 0, 100)).toBe(0);
  });

  it('thins price labels on dense ladders', () => {
    expect(labelEvery(80, 400, 18)).toBe(4);
    expect(labelEvery(8, 400, 18)).toBe(1);
  });
});
