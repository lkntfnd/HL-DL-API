import { writePrefs } from '../state/prefs';
import { applyScheme, DEFAULT_THEME, isThemeId } from './themes';

export { THEMES, type ThemeDef } from './themes';

const root = () => document.documentElement;

function initial(): string {
  const current = root().dataset['theme'];
  return isThemeId(current) ? current : DEFAULT_THEME;
}

class ThemeState {
  /** The chosen theme, persisted. */
  id = $state(initial());
  /** A theme shown temporarily (gallery focus) without being chosen. */
  preview = $state<string | null>(null);
  /** Increments whenever the theme on screen changes; canvases redraw on it. */
  revision = $state(0);

  get shown(): string {
    return this.preview ?? this.id;
  }
}

export const theme = new ThemeState();

function apply(): void {
  const el = root();
  const next = theme.shown;
  if (el.dataset['theme'] === next) return;
  // Without this every themed colour transition would run at once.
  el.toggleAttribute('data-theme-switching', true);
  el.dataset['theme'] = next;
  applyScheme(next);
  theme.revision += 1;
  requestAnimationFrame(() =>
    requestAnimationFrame(() => el.toggleAttribute('data-theme-switching', false)),
  );
}

/** Chooses and persists a theme; returns false when the id is unknown. */
export function setTheme(id: string): boolean {
  if (!isThemeId(id)) return false;
  theme.id = id;
  theme.preview = null;
  writePrefs({ theme: id });
  apply();
  return true;
}

export function previewTheme(id: string | null): void {
  if (id !== null && !isThemeId(id)) return;
  theme.preview = id === theme.id ? null : id;
  apply();
}
