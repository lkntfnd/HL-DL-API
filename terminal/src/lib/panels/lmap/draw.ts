import { price, usd } from '../../format';
import type { Ladder } from '../_market/bands';
import { heatScale } from '../_market/heat';
import type { Palette } from '../_market/palette';
import { barWidth, labelEvery, priceY, rowSpan, type Plot } from './scale';

const PAD_TOP = 16;
const PAD_BOTTOM = 18;
const PAD_RIGHT = 8;
const STRIP = 6;
const FONT_PX = 11;

export interface Geometry {
  plot: Plot;
  axisWidth: number;
  left: number;
  right: number;
  center: number;
  half: number;
}

export function geometry(width: number, height: number, axisWidth: number): Geometry {
  const left = axisWidth;
  const right = Math.max(left + 2 * STRIP + 2, width - PAD_RIGHT);
  const center = (left + right) / 2;
  return {
    plot: { top: PAD_TOP, height: Math.max(1, height - PAD_TOP - PAD_BOTTOM) },
    axisWidth,
    left,
    right,
    center,
    half: center - left - STRIP,
  };
}

export function axisWidthFor(ctx: CanvasRenderingContext2D, ladder: Ladder, font: string): number {
  ctx.font = `${FONT_PX}px ${font}`;
  const top = ladder.bands[ladder.bands.length - 1];
  const sample = price(top ? top.high : ladder.mark);
  return Math.ceil(ctx.measureText(sample).width) + 16;
}

export function drawLadder(
  ctx: CanvasRenderingContext2D,
  ladder: Ladder,
  g: Geometry,
  p: Palette,
  font: string,
  active: number,
): void {
  const { bands } = ladder;
  const count = bands.length;
  const heat = heatScale(ladder.maxBandUsd);
  const width = g.right + PAD_RIGHT;
  const plotBottom = g.plot.top + g.plot.height;
  ctx.fillStyle = p.panel;
  ctx.fillRect(0, 0, width, plotBottom + PAD_BOTTOM);
  ctx.font = `${FONT_PX}px ${font}`;
  ctx.textBaseline = 'middle';

  ctx.fillStyle = p.text3;
  ctx.textAlign = 'left';
  ctx.fillText('LONGS, CUMULATIVE', g.left + 2, PAD_TOP / 2);
  ctx.textAlign = 'right';
  ctx.fillText('SHORTS, CUMULATIVE', g.right - 2, PAD_TOP / 2);

  const every = labelEvery(count, g.plot.height, FONT_PX + 6);
  for (let i = 0; i < count; i++) {
    const band = bands[i]!;
    const { y, h } = rowSpan(i, count, g.plot);
    const inner = h > 3 ? h - 1 : h;
    if (i === active) {
      ctx.fillStyle = p.ruleStrong;
      ctx.globalAlpha = 0.35;
      ctx.fillRect(g.left, y, g.right - g.left, h);
      ctx.globalAlpha = 1;
    }
    const step = heat.step(band.longUsd + band.shortUsd);
    const fill = step > 0 ? p.heat[step - 1] : undefined;
    if (fill) {
      ctx.fillStyle = fill;
      ctx.fillRect(g.center - STRIP / 2, y, STRIP, inner);
    }
    const w = barWidth(band.cum, ladder.maxCum, g.half);
    if (w > 0) {
      ctx.fillStyle = band.side === 'below' ? p.down : p.up;
      const x = band.side === 'below' ? g.center - STRIP / 2 - 2 - w : g.center + STRIP / 2 + 2;
      ctx.fillRect(x, y, w, inner);
    }
    if (i % every === 0) {
      ctx.fillStyle = p.rule;
      ctx.fillRect(g.left - 4, y + h - 0.5, 4, 1);
      ctx.fillStyle = p.text3;
      ctx.textAlign = 'right';
      ctx.fillText(price(band.low), g.left - 6, y + h);
    }
  }

  ctx.fillStyle = p.ruleStrong;
  ctx.fillRect(Math.round(g.center) - 0.5, g.plot.top, 1, g.plot.height);

  if (count > 0) {
    const low = bands[0]!.low;
    const high = bands[count - 1]!.high;
    const my = Math.round(priceY(ladder.mark, low, high, g.plot)) + 0.5;
    ctx.strokeStyle = p.amber;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(g.left, my);
    ctx.lineTo(g.right, my);
    ctx.stroke();
    const label = price(ladder.mark);
    const lw = ctx.measureText(label).width + 8;
    ctx.fillStyle = p.amber;
    ctx.fillRect(g.left - lw - 2, my - 8, lw, 16);
    ctx.fillStyle = p.onAmber;
    ctx.textAlign = 'right';
    ctx.fillText(label, g.left - 6, my);
  }

  if (active >= 0 && active < count) {
    const { y, h } = rowSpan(active, count, g.plot);
    ctx.strokeStyle = p.amber;
    ctx.strokeRect(g.left + 0.5, Math.round(y) + 0.5, g.right - g.left - 1, Math.max(1, h - 1));
  }

  const axisY = plotBottom + PAD_BOTTOM / 2 + 1;
  ctx.fillStyle = p.text3;
  ctx.textAlign = 'center';
  ctx.fillText('$0', g.center, axisY);
  if (ladder.maxCum > 0) {
    const edge = usd(ladder.maxCum);
    ctx.textAlign = 'left';
    ctx.fillText(edge, g.left + 2, axisY);
    ctx.textAlign = 'right';
    ctx.fillText(edge, g.right - 2, axisY);
  }
}
