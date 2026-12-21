import { LINK_COLORS } from '../state/links';
import { PRESET_NAMES, PRESETS } from '../state/presets';
import { kindForMnemonic, PANEL_KINDS, panelDef } from '../panels/registry';
import {
  KEYWORDS,
  type Keyword,
  listedCoin,
  parseCommand,
  type ParseContext,
  resolveCoin,
  TYPED_IN_FULL,
} from './parse';

export type CompletionKind = 'function' | 'keyword' | 'coin' | 'argument';

export interface Completion {
  kind: CompletionKind;
  value: string;
  label: string;
  detail: string;
}

export interface CompleteContext extends ParseContext {
  coinList: readonly string[];
  layouts: readonly string[];
}

interface Candidate {
  kind: CompletionKind;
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

function keywordArguments(head: string, ctx: CompleteContext): Omit<Candidate, 'kind'>[] {
  switch (head) {
    case 'LAYOUT':
      return ctx.layouts.map((name) => ({ label: name, detail: 'workspace' }));
    case 'LINK':
      return [...LINK_COLORS.map((c) => c.toUpperCase()), 'NONE'].map((label) => ({
        label,
        detail: label === 'NONE' ? 'unlink' : 'link group',
      }));
    case 'NEW':
      return [
        { label: 'BLANK', detail: 'one quote monitor' },
        { label: 'CUSTOM', detail: 'empty, pick panels' },
        ...PRESET_NAMES.map((p) => ({ label: PRESETS[p].name, detail: 'preset' })),
      ];
    case 'CLOSE':
      return [{ label: 'WS', detail: 'close the workspace' }];
    case 'EXPORT':
      return [{ label: 'ALL', detail: 'every workspace' }];
    case 'SPLIT':
      return [
        { label: 'H', detail: 'new panel to the right' },
        { label: 'V', detail: 'new panel below' },
      ];
    default:
      return [];
  }
}

function candidatesFor(previous: string[], ctx: CompleteContext): Candidate[] {
  const functions = (symbolScopedOnly: boolean): Candidate[] =>
    PANEL_KINDS.map(panelDef)
      .filter((def) => !symbolScopedOnly || def.symbolScoped)
      .map((def) => ({ kind: 'function', label: def.mnemonic, detail: def.title }));
  if (previous.length === 0) {
    const keywords = (Object.keys(KEYWORDS) as Keyword[])
      .filter((k) => k !== 'WALLET' && k !== 'ALERT')
      .map((k): Candidate => ({ kind: 'keyword', label: k, detail: KEYWORDS[k] }));
    const coins = ctx.coinList.map((coin): Candidate => ({
      kind: 'coin',
      label: coin,
      detail: 'coin',
    }));
    return [...functions(false), ...keywords, ...coins];
  }
  if (previous.length > 1) return [];
  const head = previous[0]!;
  const upper = head.toUpperCase();
  if (upper === 'ADD') return functions(false);
  const isWord = Object.hasOwn(KEYWORDS, upper) || kindForMnemonic(head) !== null;
  const coin = isWord ? listedCoin(head, ctx) : resolveCoin(head, ctx);
  return [
    ...keywordArguments(upper, ctx).map((c): Candidate => ({ kind: 'argument', ...c })),
    ...(coin === null ? [] : functions(true)),
    ...(coin === null
      ? []
      : [{ kind: 'argument', label: 'ALERT', detail: 'price alert' } as Candidate]),
  ];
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
    kind: candidate.kind,
    value: `${prefix}${candidate.label} `,
    label: candidate.label,
    detail: candidate.detail,
  }));
}

export type EnterAction = { run: string } | { fill: string };

export function enterAction(
  input: string,
  completions: readonly Completion[],
  active: number,
  ctx: ParseContext,
): EnterAction {
  const chosen = completions[active];
  if (!chosen) return { run: input };
  const parsed = parseCommand(chosen.value, ctx);
  const destructive = parsed.ok && TYPED_IN_FULL.has(parsed.command.type);
  return destructive ? { fill: chosen.value } : { run: chosen.value };
}
