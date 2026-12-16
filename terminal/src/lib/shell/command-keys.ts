export interface CommandLineState {
  listOpen: boolean;
  moved: boolean;
  hasText: boolean;
}

export type EscapeAction = 'close-list' | 'clear' | 'leave';

export function escapeAction(s: CommandLineState): EscapeAction {
  if (s.listOpen) return 'close-list';
  return s.hasText ? 'clear' : 'leave';
}

export function tabAccepts(s: CommandLineState, shift: boolean): boolean {
  return s.listOpen && s.moved && !shift;
}
