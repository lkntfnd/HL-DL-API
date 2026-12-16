import { PANEL_KINDS, panelDef } from '../panels/registry';
import { LINK_COLORS } from '../state/links';
import { PRESET_NAMES, PRESETS } from '../state/presets';
import { KEYWORDS, type Keyword, resolveCoin, type ParseContext } from './parse';

export interface Completion {
  value: string;
  label: string;
  detail: string;
}

export interface CompleteContext extends ParseContext {
  coinList: readonly string[];
  layouts: readonly string[];
}

interface Candidate {
  label: string;
  detail: string;
}

export const MAX_COMPLETIONS = 8;

export function matchScore(query: string, candidate: string): number | null {
  const q = query.toLowerCase();
  const c = candidate.toLowerCase();
  if (c === q) return 0;
  if (c.startsWith(q)) return 1;
  let i = 0;
  for (const ch of c) if (ch === q[i]) i++;
  return i === q.length ? 2 : null;
}

function candidatesFor(previous: string[], ctx: CompleteContext): Candidate[] {
  const functions = (symbolScopedOnly: boolean) =>
    PANEL_KINDS.map(panelDef)
      .filter((def) => !symbolScopedOnly || def.symbolScoped)
      .map((def) => ({ label: def.mnemonic, detail: def.title }));
  if (previous.length === 0) {
    const keywords = (Object.keys(KEYWORDS) as Keyword[])
      .filter((k) => k !== 'WALLET')
      .map((k) => ({ label: k, detail: KEYWORDS[k] }));
    const coins = ctx.coinList.map((coin) => ({ label: coin, detail: 'coin' }));
    return [...functions(false), ...keywords, ...coins];
  }
  if (previous.length > 1) return [];
  const head = previous[0]!.toUpperCase();
  if (head === 'LAYOUT') return ctx.layouts.map((name) => ({ label: name, detail: 'workspace' }));
  if (head === 'LINK') {
    return [...LINK_COLORS.map((c) => c.toUpperCase()), 'NONE'].map((label) => ({
      label,
      detail: label === 'NONE' ? 'unlink' : 'link group',
    }));
  }
  if (head === 'ADD') return functions(false);
  if (head === 'NEW') {
    return [
      { label: 'BLANK', detail: 'one quote monitor' },
      { label: 'CUSTOM', detail: 'empty, pick panels' },
      ...PRESET_NAMES.map((p) => ({ label: PRESETS[p].name, detail: 'preset' })),
    ];
  }
  if (head === 'CLOSE') return [{ label: 'WS', detail: 'close the workspace' }];
  if (head === 'EXPORT') return [{ label: 'ALL', detail: 'every workspace' }];
  if (head === 'SPLIT') {
    return [
      { label: 'H', detail: 'new panel to the right' },
      { label: 'V', detail: 'new panel below' },
    ];
  }
  if (resolveCoin(previous[0]!, ctx) !== null) return functions(true);
  return [];
}

export function complete(input: string, ctx: CompleteContext): Completion[] {
  const endsWithSpace = /\s$/.test(input);
  const tokens = input.trim().split(/\s+/).filter(Boolean);
  const current = endsWithSpace ? '' : (tokens.pop() ?? '');
  if (current === '' && tokens.length === 0) return [];
  const prefix = tokens.length > 0 ? `${tokens.join(' ')} ` : '';
  const scored: { candidate: Candidate; score: number }[] = [];
  for (const candidate of candidatesFor(tokens, ctx)) {
    const score = current === '' ? 1 : matchScore(current, candidate.label);
    if (score !== null) scored.push({ candidate, score });
  }
  if (current !== '') {
    scored.sort(
      (a, b) =>
        a.score - b.score ||
        a.candidate.label.length - b.candidate.label.length ||
        a.candidate.label.localeCompare(b.candidate.label),
    );
  }
  return scored.slice(0, MAX_COMPLETIONS).map(({ candidate }) => ({
    value: `${prefix}${candidate.label} `,
    label: candidate.label,
    detail: candidate.detail,
  }));
}

export function inputForEnter(
  input: string,
  completions: readonly Completion[],
  active: number,
): string {
  const chosen = completions[active];
  if (chosen) return chosen.value;
  const current = /\s$/.test(input) ? '' : (input.trim().split(/\s+/).at(-1) ?? '');
  const top = completions[0];
  if (!top || current === '') return input;
  const exact = completions.some((c) => c.label.toLowerCase() === current.toLowerCase());
  return exact ? input : top.value;
}
