export interface Palette {
  panel: string;
  ground: string;
  rule: string;
  ruleStrong: string;
  amber: string;
  onAmber: string;
  text: string;
  text2: string;
  text3: string;
  up: string;
  down: string;
  heat: readonly string[];
}

const TOKENS = {
  panel: '--panel',
  ground: '--ground',
  rule: '--rule',
  ruleStrong: '--rule-strong',
  amber: '--amber',
  onAmber: '--on-amber',
  text: '--text',
  text2: '--text-2',
  text3: '--text-3',
  up: '--up',
  down: '--down',
} as const;

export const HEAT_TOKENS = ['--heat-1', '--heat-2', '--heat-3', '--heat-4', '--heat-5', '--heat-6'];

export function readPalette(el: Element): Palette {
  const style = getComputedStyle(el);
  const read = (name: string) => style.getPropertyValue(name).trim();
  const entries = Object.entries(TOKENS).map(([key, name]) => [key, read(name)]);
  return {
    ...(Object.fromEntries(entries) as Omit<Palette, 'heat'>),
    heat: HEAT_TOKENS.map(read),
  };
}

export function withAlpha(hex: string, alpha: number): string {
  const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex.trim());
  if (!m) return hex;
  const [r, g, b] = [m[1], m[2], m[3]].map((h) => parseInt(h ?? '0', 16));
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}
