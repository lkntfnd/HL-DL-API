export const RELOAD_KEY = 'hldl.chunk-reload';

/** Reload once per session after a failed lazy import (a rebuild removed the old chunks). Returns true when it reloaded. */
export function reloadOnce(
  store: Pick<Storage, 'getItem' | 'setItem'>,
  reload: () => void,
): boolean {
  try {
    if (store.getItem(RELOAD_KEY) !== null) return false;
    store.setItem(RELOAD_KEY, String(Date.now()));
  } catch {
    return false;
  }
  reload();
  return true;
}
