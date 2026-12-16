import { ApiError, fetchJson, onUnauthorized, setApiKey } from '../api/client';
import { stream } from '../api/stream.svelte';
import { pool } from '../data/resource.svelte';

const STORAGE_KEY = 'hldl.apiKey';

export type AuthState =
  { phase: 'signed-out'; message: string | null } | { phase: 'signed-in'; remembered: boolean };

function storages(): Storage[] {
  if (typeof window === 'undefined') return [];
  return [window.sessionStorage, window.localStorage];
}

function readStoredKey(): { key: string; remembered: boolean } | null {
  for (const storage of storages()) {
    try {
      const key = storage.getItem(STORAGE_KEY);
      if (key) return { key, remembered: storage === window.localStorage };
    } catch {
      // Storage can be disabled; the key gate asks again.
    }
  }
  return null;
}

function clearStoredKey(): void {
  for (const storage of storages()) {
    try {
      storage.removeItem(STORAGE_KEY);
    } catch {
      // Nothing stored when storage is disabled.
    }
  }
}

export function explainKeyError(error: unknown, origin: string): string {
  if (!(error instanceof ApiError)) return 'The key could not be checked.';
  const wait =
    error.retryAfterMs !== null ? ` Try again in ${Math.ceil(error.retryAfterMs / 1000)} s.` : '';
  switch (error.code) {
    case 'missing_api_key':
    case 'invalid_api_key':
      return 'The server did not accept this key. It must hash to an entry in HLDL_API_KEY_HASHES or HLDL_API_KEYS_FILE; hldl-server keygen prints a new key and its hash.';
    case 'auth_rate_limited':
      return `Too many wrong keys were sent from this address, so the server is refusing attempts for now.${wait}`;
    case 'rate_limited':
      return `The server is limiting requests from this address.${wait}`;
    case 'network':
      return `The server at ${origin} could not be reached. Check that hldl-server is running.`;
    case 'timeout':
      return `The server at ${origin} did not answer within 15 s.`;
    default:
      return `The server answered HTTP ${error.status} (${error.code}): ${error.message}`;
  }
}

class Auth {
  state = $state.raw<AuthState>({ phase: 'signed-out', message: null });

  restore(): void {
    const stored = readStoredKey();
    if (stored) this.#signIn(stored.key, stored.remembered);
  }

  async verify(key: string): Promise<string | null> {
    try {
      await fetchJson('/api/status.json', { apiKey: key, timeoutMs: 15_000 });
      return null;
    } catch (error) {
      return explainKeyError(error, window.location.origin);
    }
  }

  accept(key: string, remember: boolean): void {
    clearStoredKey();
    try {
      (remember ? window.localStorage : window.sessionStorage).setItem(STORAGE_KEY, key);
    } catch {
      // The session still works with the key in memory only.
    }
    this.#signIn(key, remember);
  }

  signOut(message: string | null = null): void {
    clearStoredKey();
    setApiKey(null);
    stream.setEnabled(false);
    this.state = { phase: 'signed-out', message };
  }

  #signIn(key: string, remembered: boolean): void {
    setApiKey(key);
    this.state = { phase: 'signed-in', remembered };
    stream.setEnabled(true);
    pool.resumeAll();
  }
}

export const auth = new Auth();

onUnauthorized(() => {
  if (auth.state.phase === 'signed-in') {
    auth.signOut('The server stopped accepting the saved key. Enter a valid key to continue.');
  }
});
