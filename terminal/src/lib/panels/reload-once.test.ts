import { describe, expect, it } from 'vitest';
import { reloadOnce } from './reload-once';

function memory(seed: Record<string, string> = {}) {
  const data = new Map(Object.entries(seed));
  return {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
  };
}

describe('reloadOnce', () => {
  it('reloads the first time and marks the session', () => {
    const store = memory();
    let reloads = 0;
    expect(reloadOnce(store, () => reloads++)).toBe(true);
    expect(reloads).toBe(1);
    expect(store.getItem('hldl.chunk-reload')).not.toBeNull();
  });

  it('does not reload a second time', () => {
    let reloads = 0;
    expect(reloadOnce(memory({ 'hldl.chunk-reload': '1' }), () => reloads++)).toBe(false);
    expect(reloads).toBe(0);
  });

  it('does not reload when storage throws', () => {
    const broken = {
      getItem: () => {
        throw new Error('denied');
      },
      setItem: () => {},
    };
    let reloads = 0;
    expect(reloadOnce(broken, () => reloads++)).toBe(false);
    expect(reloads).toBe(0);
  });
});
