export interface ThemeDef {
  id: string;
  name: string;
  scheme: 'dark' | 'light';
  note: string;
}

export const DEFAULT_THEME = 'amber';

export const THEMES: readonly ThemeDef[] = [
  {
    id: 'amber',
    name: 'Amber',
    scheme: 'dark',
    note: 'Warm black with amber chrome. The default.',
  },
  {
    id: 'phosphor',
    name: 'Phosphor',
    scheme: 'dark',
    note: 'Green screen; up is blue, down is red.',
  },
  { id: 'ice', name: 'Ice', scheme: 'dark', note: 'Blue-black with pale blue chrome.' },
  { id: 'graphite', name: 'Graphite', scheme: 'dark', note: 'Neutral greys with white chrome.' },
  { id: 'solarized', name: 'Solarized dark', scheme: 'dark', note: 'Teal ground, yellow chrome.' },
  { id: 'nord', name: 'Polar night', scheme: 'dark', note: 'Slate ground, frost blue chrome.' },
  { id: 'mono', name: 'High contrast', scheme: 'dark', note: 'Black and white, yellow focus.' },
  {
    id: 'okabe',
    name: 'Colour-blind safe',
    scheme: 'dark',
    note: 'Up is blue, down is orange (Okabe-Ito).',
  },
  { id: 'paper', name: 'Paper', scheme: 'light', note: 'Warm paper for daylight.' },
  { id: 'daylight', name: 'Daylight', scheme: 'light', note: 'Neutral light grey, blue chrome.' },
];

export function isThemeId(id: unknown): id is string {
  return typeof id === 'string' && THEMES.some((t) => t.id === id);
}

export function themeName(id: string): string {
  return THEMES.find((t) => t.id === id)?.name ?? id;
}

export function schemeOf(id: string): ThemeDef['scheme'] {
  return THEMES.find((t) => t.id === id)?.scheme ?? 'dark';
}

/** Keeps the browser's own controls and scrollbars in step with the theme. */
export function applyScheme(id: string): void {
  document.querySelector('meta[name="color-scheme"]')?.setAttribute('content', schemeOf(id));
}
