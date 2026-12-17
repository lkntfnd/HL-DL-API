import { describe, expect, it } from 'vitest';
import css from '../../styles/themes.css?raw';
import bootScript from '../../../public/theme-boot.js?raw';
import { PREFS_KEY } from '../state/prefs';
import { THEMES } from './themes';

const TOKENS = [
  'ground',
  'panel',
  'panel-raised',
  'rule',
  'rule-strong',
  'amber',
  'amber-hover',
  'amber-pressed',
  'amber-dim',
  'amber-wash',
  'on-amber',
  'text',
  'text-2',
  'text-3',
  'up',
  'down',
  'up-wash',
  'down-wash',
  'link-amber',
  'link-cyan',
  'link-magenta',
  'link-lime',
  'heat-1',
  'heat-2',
  'heat-3',
  'heat-4',
  'heat-5',
  'heat-6',
  'focus',
  'selection',
] as const;
type Token = (typeof TOKENS)[number];

const TEXT_PAIRS: [Token, Token][] = [
  ...(['text', 'text-2', 'text-3', 'amber', 'up', 'down'] as const).flatMap((fg) =>
    (['ground', 'panel', 'panel-raised'] as const).map((bg): [Token, Token] => [fg, bg]),
  ),
  ['amber', 'amber-wash'],
  ['text', 'amber-wash'],
  ['text-2', 'amber-wash'],
  ['text-3', 'amber-wash'],
  ['text-3', 'up-wash'],
  ['text-3', 'down-wash'],
  ['on-amber', 'amber'],
  ['on-amber', 'amber-hover'],
  ['on-amber', 'amber-pressed'],
  ['on-amber', 'text'],
  ['on-amber', 'link-amber'],
  ['on-amber', 'link-cyan'],
  ['on-amber', 'link-magenta'],
  ['on-amber', 'link-lime'],
  ['up', 'up-wash'],
  ['down', 'down-wash'],
  ['text', 'selection'],
];

const UI_PAIRS: [Token, Token][] = [
  ['rule-strong', 'ground'],
  ['rule-strong', 'panel'],
  ['rule-strong', 'panel-raised'],
  ['rule-strong', 'amber-wash'],
  ['focus', 'amber-wash'],
  ['amber-dim', 'panel-raised'],
  ['focus', 'ground'],
  ['focus', 'panel'],
  ['focus', 'panel-raised'],
  ['amber-dim', 'ground'],
  ['amber-dim', 'panel'],
  ['link-amber', 'panel'],
  ['link-cyan', 'panel'],
  ['link-magenta', 'panel'],
  ['link-lime', 'panel'],
  ...(['link-amber', 'link-cyan', 'link-magenta', 'link-lime'] as const).flatMap((fg) =>
    (['ground', 'panel-raised'] as const).map((bg): [Token, Token] => [fg, bg]),
  ),
  ...([1, 2, 3, 4, 5, 6] as const).map((n): [Token, Token] => [`heat-${n}`, 'panel']),
];

interface Block {
  scheme: string | undefined;
  values: Map<string, string>;
}

function parseThemes(source: string): Map<string, Block> {
  const out = new Map<string, Block>();
  for (const [, selector = '', body = ''] of source.matchAll(/([^{}]*)\{([^{}]*)\}/g)) {
    const id = /\[data-theme='([a-z-]+)'\]/.exec(selector)?.[1];
    if (!id) continue;
    const values = new Map(
      [...body.matchAll(/--([a-z0-9-]+):\s*([^;]+);/g)].map((m) => [m[1]!, m[2]!.trim()]),
    );
    out.set(id, { scheme: /color-scheme:\s*(\w+)/.exec(body)?.[1], values });
  }
  return out;
}

const channels = (hex: string) =>
  [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];

function luminance(hex: string): number {
  const [r, g, b] = channels(hex);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

function oklabL(hex: string): number {
  const [r, g, b] = channels(hex);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
}

const themes = parseThemes(css);

describe('themes.css', () => {
  it('defines exactly the themes the picker lists', () => {
    expect([...themes.keys()].sort()).toEqual(THEMES.map((t) => t.id).sort());
    expect(THEMES.length).toBeGreaterThanOrEqual(10);
    expect(THEMES.filter((t) => t.scheme === 'light').length).toBeGreaterThanOrEqual(2);
  });

  it('makes amber the root default', () => {
    expect(css).toMatch(/:root,\s*\[data-theme='amber'\]\s*\{/);
  });

  describe.each(THEMES.map((t) => [t.id, t] as const))('%s', (id, def) => {
    const block = themes.get(id)!;
    const color = (token: Token) => block.values.get(token)!;

    it('sets color-scheme and every colour token as #rrggbb', () => {
      expect(block.scheme).toBe(def.scheme);
      for (const token of TOKENS) expect(color(token), token).toMatch(/^#[0-9a-f]{6}$/);
    });

    it.each(TEXT_PAIRS)('%s on %s reaches 4.5:1', (fg, bg) => {
      expect(contrast(color(fg), color(bg))).toBeGreaterThanOrEqual(4.5);
    });

    it.each(UI_PAIRS)('%s against %s reaches 3:1', (fg, bg) => {
      expect(contrast(color(fg), color(bg))).toBeGreaterThanOrEqual(3);
    });

    it('steps the heat ramp monotonically in lightness', () => {
      const ls = [1, 2, 3, 4, 5, 6].map((n) => oklabL(color(`heat-${n}` as Token)));
      const steps = ls.slice(1).map((l, i) => Math.sign(l - ls[i]!));
      expect(new Set(steps).size, ls.map((l) => l.toFixed(3)).join(' ')).toBe(1);
      expect(steps[0]).not.toBe(0);
    });

    it('keeps the strongest heat band apart from the text colour', () => {
      expect(color('heat-6')).not.toBe(color('text'));
    });
  });
});

describe('contrast', () => {
  it('matches the WCAG reference values', () => {
    expect(contrast('#ffffff', '#000000')).toBeCloseTo(21, 5);
    expect(contrast('#777777', '#ffffff')).toBeCloseTo(4.48, 2);
  });
});

describe('theme-boot.js', () => {
  it('reads the prefs key the app writes', () => {
    expect(bootScript).toContain(`getItem('${PREFS_KEY}')`);
  });

  it('accepts every theme id', () => {
    const pattern = /\/(\^\[a-z\]\{1,24\}\$)\//.exec(bootScript)?.[1];
    expect(pattern).toBeDefined();
    for (const t of THEMES) expect(t.id).toMatch(new RegExp(pattern!));
  });

  it('lists exactly the light themes', () => {
    const list = /var light = \[([^\]]*)\]/.exec(bootScript)?.[1] ?? '';
    const ids = list.split(',').map((x) => x.trim().replace(/'/g, ''));
    expect(ids).toEqual(THEMES.filter((t) => t.scheme === 'light').map((t) => t.id));
  });
});
