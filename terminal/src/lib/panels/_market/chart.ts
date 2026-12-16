import {
  ColorType,
  CrosshairMode,
  LineStyle,
  type ChartOptions,
  type DeepPartial,
  type UTCTimestamp,
} from 'lightweight-charts';
import { price } from '../../format';
import type { Palette } from './palette';

export function chartOptions(p: Palette, fontFamily: string): DeepPartial<ChartOptions> {
  const line = {
    color: p.amber,
    width: 1 as const,
    style: LineStyle.Solid,
    labelBackgroundColor: p.amber,
  };
  return {
    autoSize: true,
    layout: {
      background: { type: ColorType.Solid, color: p.panel },
      textColor: p.text3,
      fontFamily,
      fontSize: 11,
      attributionLogo: false,
      panes: { separatorColor: p.rule, separatorHoverColor: p.ruleStrong, enableResize: true },
    },
    grid: {
      vertLines: { color: p.rule, style: LineStyle.Solid },
      horzLines: { color: p.rule, style: LineStyle.Solid },
    },
    crosshair: { mode: CrosshairMode.Normal, vertLine: line, horzLine: line },
    rightPriceScale: { borderColor: p.rule },
    timeScale: { borderColor: p.rule, timeVisible: true, secondsVisible: false },
    localization: { priceFormatter: (value: number) => price(value) },
  };
}

export const toUtcSeconds = (ms: number) => Math.floor(ms / 1000) as UTCTimestamp;
