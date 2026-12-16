import { describe, expect, it } from 'vitest';
import { escapeAction, tabAccepts } from './command-keys';

describe('escapeAction', () => {
  it('closes the completions before it clears the line', () => {
    expect(escapeAction({ listOpen: true, moved: true, hasText: true })).toBe('close-list');
    expect(escapeAction({ listOpen: false, moved: false, hasText: true })).toBe('clear');
    expect(escapeAction({ listOpen: false, moved: false, hasText: false })).toBe('leave');
  });
});

describe('tabAccepts', () => {
  it('accepts only a completion the user moved to', () => {
    expect(tabAccepts({ listOpen: true, moved: true, hasText: true }, false)).toBe(true);
    expect(tabAccepts({ listOpen: true, moved: false, hasText: true }, false)).toBe(false);
    expect(tabAccepts({ listOpen: true, moved: true, hasText: true }, true)).toBe(false);
    expect(tabAccepts({ listOpen: false, moved: true, hasText: true }, false)).toBe(false);
  });
});
