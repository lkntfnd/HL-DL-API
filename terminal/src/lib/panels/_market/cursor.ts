import type { IChartApi, ISeriesApi, SeriesType, UTCTimestamp } from 'lightweight-charts';

export type CursorMove = 'left' | 'right' | 'first' | 'last';

export const CURSOR_KEYS: Readonly<Record<string, CursorMove>> = {
  ArrowLeft: 'left',
  ArrowRight: 'right',
  Home: 'first',
  End: 'last',
};

export function cursorIndex(count: number, at: number, move: CursorMove): number {
  if (move === 'first') return 0;
  if (move === 'last') return count - 1;
  const from = at < 0 ? count - 1 : at;
  return Math.min(count - 1, Math.max(0, from + (move === 'left' ? -1 : 1)));
}

export function placeCursor(
  chart: IChartApi,
  series: ISeriesApi<SeriesType>,
  index: number,
  time: number,
  value: number,
): void {
  const scale = chart.timeScale();
  const visible = scale.getVisibleLogicalRange();
  if (visible && (index < visible.from + 1 || index > visible.to - 1)) {
    const span = visible.to - visible.from;
    const from = index < visible.from + 1 ? index - 1 : index + 1 - span;
    scale.setVisibleLogicalRange({ from, to: from + span });
  }
  chart.setCrosshairPosition(value, time as UTCTimestamp, series);
}
