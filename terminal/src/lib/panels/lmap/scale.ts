export interface Plot {
  top: number;
  height: number;
}

// Bands run price-ascending; row 0 is drawn at the bottom of the plot.
export function rowSpan(index: number, count: number, plot: Plot): { y: number; h: number } {
  const h = plot.height / count;
  return { y: plot.top + (count - 1 - index) * h, h };
}

export function indexAtY(y: number, count: number, plot: Plot): number {
  if (count === 0 || y < plot.top || y >= plot.top + plot.height) return -1;
  const fromTop = Math.floor(((y - plot.top) / plot.height) * count);
  return count - 1 - fromTop;
}

export function priceY(price: number, low: number, high: number, plot: Plot): number {
  return plot.top + ((high - price) / (high - low)) * plot.height;
}

export function barWidth(usd: number, max: number, half: number): number {
  return max > 0 ? (Math.max(0, usd) / max) * half : 0;
}

export function labelEvery(count: number, height: number, minGap: number): number {
  if (count === 0) return 1;
  return Math.max(1, Math.ceil(minGap / (height / count)));
}
