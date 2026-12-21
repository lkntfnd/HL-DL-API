export const PREFS_KEY = 'hldl.prefs';

export interface Prefs {
  singleKeys: boolean;
  theme: string | null;
  onboarded: boolean;
  browserNotify: boolean;
}

function readRaw(): Record<string, unknown> {
  try {
    const raw: unknown = JSON.parse(window.localStorage.getItem(PREFS_KEY) ?? '{}');
    return typeof raw === 'object' && raw !== null && !Array.isArray(raw)
      ? (raw as Record<string, unknown>)
      : {};
  } catch {
    return {};
  }
}

export function parsePrefs(raw: Record<string, unknown>): Prefs {
  return {
    singleKeys: raw['singleKeys'] !== false,
    theme: typeof raw['theme'] === 'string' ? raw['theme'] : null,
    onboarded: raw['onboarded'] === true,
    browserNotify: raw['browserNotify'] === true,
  };
}

export function readPrefs(): Prefs {
  return parsePrefs(readRaw());
}

/** Merges `patch` into the stored prefs; returns false when storage is blocked or full. */
export function writePrefs(patch: Partial<Prefs>): boolean {
  try {
    window.localStorage.setItem(PREFS_KEY, JSON.stringify({ ...readRaw(), ...patch }));
    return true;
  } catch {
    return false;
  }
}
