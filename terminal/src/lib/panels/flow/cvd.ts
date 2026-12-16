import type { UTCTimestamp } from 'lightweight-charts';
import type { components } from '../../api/schema';

type CvdPoint = components['schemas']['CvdPoint'];
type FlowSummary = components['schemas']['FlowSummary'];
export type CoinFlow = components['schemas']['CoinFlow'];

export const FLOW_WINDOWS = ['5m', '15m', '1h', '4h', '24h'] as const;
export type FlowWindow = (typeof FLOW_WINDOWS)[number];

export interface FlowPoint {
  time: UTCTimestamp;
  delta: number;
  cvd: number;
}

export function flowPoints(points: readonly CvdPoint[]): FlowPoint[] {
  const byTime = new Map<number, FlowPoint>();
  for (const p of points) {
    if (!Number.isFinite(p.time) || !Number.isFinite(p.delta) || !Number.isFinite(p.cvd)) continue;
    const time = Math.floor(p.time / 1000) as UTCTimestamp;
    byTime.set(time, { time, delta: p.delta, cvd: p.cvd });
  }
  return [...byTime.values()].sort((a, b) => a.time - b.time);
}

export function deltaBars(points: readonly FlowPoint[], up: string, down: string) {
  return points.map((p) => ({ time: p.time, value: p.delta, color: p.delta >= 0 ? up : down }));
}

export function cvdLine(points: readonly FlowPoint[]) {
  return points.map((p) => ({ time: p.time, value: p.cvd }));
}

export function coinFlow(summary: FlowSummary | null, coin: string): CoinFlow | null {
  return summary?.coins.find((c) => c.coin === coin) ?? null;
}

export function buyShare(flow: CoinFlow): number | null {
  const total = flow.buy_usd + flow.sell_usd;
  return total > 0 ? flow.buy_usd / total : null;
}
