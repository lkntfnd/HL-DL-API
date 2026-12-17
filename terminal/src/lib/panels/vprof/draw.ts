import { price, usd } from '../../format';
import type { Palette } from '../_market/palette';
import type { Profile, ProfileStats } from '../_market/profile';
import { labelEvery, priceY, rowSpan, type Plot } from '../lmap/scale';

const PAD_TOP = 8;
const PAD_BOTTOM = 18;
const PAD_RIGHT = 40;
const VA_STRIP = 3;
const FONT_PX = 11;
// Outside the value area, still at least 3:1 against the panel in every theme.
const DIM_ALPHA = 0.75;
const HATCH_PX = 4;

export interface Geometry {
  plot: Plot;
  left: number;
  right: number;
  /** Price slots between the lowest bucket's low edge and the highest bucket's high edge. */
  slots: number;
  low: number;
}

export function geometry(
  ctx: CanvasRenderingContext2D,
  profile: Profile,
  width: number,
  height: number,
  font: string,
): Geometry | null {
  const first = profile.rows[0];
  const last = profile.rows[profile.rows.length - 1];
  if (!first || !last) return null;
  ctx.font = `${FONT_PX}px ${font}`;
  const left = Math.ceil(ctx.measureText(price(last.price + profile.bucketSize)).width) + 18;
  const slots = Math.max(1, Math.round((last.price - first.price) / profile.bucketSize) + 1);
  return {
    plot: { top: PAD_TOP, height: Math.max(1, height - PAD_TOP - PAD_BOTTOM) },
    left,
    right: Math.max(left + 8, width - PAD_RIGHT),
    slots,
    low: first.price,
  };
}

export const slotOf = (profile: Profile, g: Geometry, rowPrice: number) =>
  Math.round((rowPrice - g.low) / profile.bucketSize);

export function drawProfile(
  ctx: CanvasRenderingContext2D,
  profile: Profile,
  stats: ProfileStats,
  g: Geometry,
  p: Palette,
  font: string,
  active: number,
): void {
  const width = g.right + PAD_RIGHT;
  const bottom = g.plot.top + g.plot.height;
  ctx.fillStyle = p.panel;
  ctx.fillRect(0, 0, width, bottom + PAD_BOTTOM);
  ctx.font = `${FONT_PX}px ${font}`;
  ctx.textBaseline = 'middle';
  const span = g.right - g.left - 2;
  const every = labelEvery(g.slots, g.plot.height, FONT_PX + 6);

  profile.rows.forEach((row, i) => {
    const slot = slotOf(profile, g, row.price);
    const { y, h } = rowSpan(slot, g.slots, g.plot);
    const inner = Math.max(1, h > 3 ? h - 1 : h);
    if (i === active) {
      ctx.fillStyle = p.ruleStrong;
      ctx.globalAlpha = 0.35;
      ctx.fillRect(g.left, y, g.right - g.left, h);
      ctx.globalAlpha = 1;
    }
    const total = row.buyUsd + row.sellUsd;
    const len = stats.maxRow > 0 ? (total / stats.maxRow) * span : 0;
    const buyLen = total > 0 ? (row.buyUsd / total) * len : 0;
    const gap = buyLen > 0 && buyLen < len ? 1 : 0;
    ctx.globalAlpha = i >= stats.vaLow && i <= stats.vaHigh ? 1 : DIM_ALPHA;
    ctx.fillStyle = p.up;
    ctx.fillRect(g.left + 2, y, Math.max(0, buyLen - gap), inner);
    ctx.fillStyle = p.down;
    ctx.fillRect(g.left + 2 + buyLen, y, len - buyLen, inner);
    ctx.globalAlpha = 1;
    hatch(ctx, g.left + 2 + buyLen, y, len - buyLen, inner, p.panel);
    if (i === stats.poc) {
      ctx.strokeStyle = p.amber;
      ctx.lineWidth = 1;
      ctx.strokeRect(
        g.left + 2.5,
        Math.round(y) + 0.5,
        Math.max(1, len - 1),
        Math.max(1, inner - 1),
      );
      ctx.fillStyle = p.amber;
      ctx.textAlign = 'left';
      ctx.fillText('POC', Math.min(g.left + 2 + len + 4, g.right + 4), y + h / 2);
    }
  });

  for (let slot = 0; slot < g.slots; slot += every) {
    const { y, h } = rowSpan(slot, g.slots, g.plot);
    ctx.fillStyle = p.rule;
    ctx.fillRect(g.left - 4, y + h - 0.5, 4, 1);
    ctx.fillStyle = p.text3;
    ctx.textAlign = 'right';
    ctx.fillText(price(g.low + slot * profile.bucketSize), g.left - 6, y + h);
  }

  const vaLow = profile.rows[stats.vaLow];
  const vaHigh = profile.rows[stats.vaHigh];
  if (vaLow && vaHigh) {
    const lo = rowSpan(slotOf(profile, g, vaLow.price), g.slots, g.plot);
    const hi = rowSpan(slotOf(profile, g, vaHigh.price), g.slots, g.plot);
    ctx.fillStyle = p.text3;
    ctx.fillRect(g.left - 1 - VA_STRIP, hi.y, VA_STRIP, lo.y + lo.h - hi.y);
  }

  const high = g.low + g.slots * profile.bucketSize;
  if (profile.mark !== null && profile.mark >= g.low && profile.mark <= high) {
    const my = Math.round(priceY(profile.mark, g.low, high, g.plot)) + 0.5;
    ctx.strokeStyle = p.amber;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(g.left, my);
    ctx.lineTo(g.right, my);
    ctx.stroke();
    const label = price(profile.mark);
    const lw = ctx.measureText(label).width + 8;
    ctx.fillStyle = p.amber;
    ctx.fillRect(g.left - lw - 2, my - 8, lw, 16);
    ctx.fillStyle = p.onAmber;
    ctx.textAlign = 'right';
    ctx.fillText(label, g.left - 6, my);
  }

  if (active >= 0) {
    const row = profile.rows[active];
    if (row) {
      const { y, h } = rowSpan(slotOf(profile, g, row.price), g.slots, g.plot);
      ctx.strokeStyle = p.text;
      ctx.lineWidth = 1;
      ctx.strokeRect(g.left + 0.5, Math.round(y) + 0.5, g.right - g.left - 1, Math.max(1, h - 1));
    }
  }

  const axisY = bottom + PAD_BOTTOM / 2 + 1;
  ctx.fillStyle = p.text3;
  ctx.textAlign = 'left';
  ctx.fillText('$0', g.left + 2, axisY);
  if (stats.maxRow > 0) {
    ctx.textAlign = 'right';
    ctx.fillText(usd(stats.maxRow), g.right, axisY);
  }
}

// Diagonal stripes mark sell volume, so buy and sell differ by more than hue.
function hatch(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  color: string,
): void {
  if (w < 2 || h < 2) return;
  ctx.save();
  ctx.beginPath();
  ctx.rect(x, y, w, h);
  ctx.clip();
  ctx.strokeStyle = color;
  ctx.lineWidth = 1;
  ctx.beginPath();
  const start = Math.floor((x - h) / HATCH_PX) * HATCH_PX;
  for (let sx = start; sx < x + w; sx += HATCH_PX) {
    ctx.moveTo(sx, y + h);
    ctx.lineTo(sx + h, y);
  }
  ctx.stroke();
  ctx.restore();
}
