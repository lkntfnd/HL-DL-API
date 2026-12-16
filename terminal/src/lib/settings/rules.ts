import { CHANNELS, RULE_KINDS, type Channel, type NotifyRule, type RuleKind } from '../api/notify';
import { isCoin, normalizeCoin } from '../state/links';

export const RULE_LABEL: Record<RuleKind, string> = {
  liquidation: 'Liquidations',
  whale_trade: 'Whale trades',
  position_change: 'Position changes',
  near_liquidation: 'Near liquidation',
  hlp_flip: 'HLP flips',
  funding: 'Funding',
};

/** Form state of one rule row; numbers stay text until the row is checked. */
export interface RuleRow {
  kind: RuleKind;
  enabled: boolean;
  minUsd: string;
  coins: string;
  distance: string;
  cooldown: string;
  channels: Record<Channel, boolean>;
}

const DEFAULTS: Record<RuleKind, { minUsd: number | null; distance: number | null }> = {
  liquidation: { minUsd: 100_000, distance: null },
  whale_trade: { minUsd: 500_000, distance: null },
  position_change: { minUsd: 1_000_000, distance: null },
  near_liquidation: { minUsd: 1_000_000, distance: 2 },
  hlp_flip: { minUsd: null, distance: null },
  funding: { minUsd: null, distance: null },
};

export const usesDistance = (kind: RuleKind) => kind === 'near_liquidation';

const text = (n: number | null) => (n === null ? '' : String(n));

/** One row per rule kind, in a fixed order; kinds the server has no rule for start disabled. */
export function ruleRows(rules: readonly NotifyRule[]): RuleRow[] {
  return RULE_KINDS.map((kind) => {
    const rule = rules.find((r) => r.kind === kind);
    const channels = Object.fromEntries(
      CHANNELS.map((c) => [c, rule?.channels.includes(c) ?? false]),
    ) as Record<Channel, boolean>;
    return {
      kind,
      enabled: rule?.enabled ?? false,
      minUsd: text(rule ? rule.min_usd : DEFAULTS[kind].minUsd),
      coins: rule?.coins.join(', ') ?? '',
      distance: text(rule ? rule.max_distance_pct : DEFAULTS[kind].distance),
      cooldown: String(rule?.cooldown_secs ?? 300),
      channels,
    };
  });
}

export type RowErrors = Partial<Record<'minUsd' | 'coins' | 'distance' | 'cooldown', string>>;

function number(raw: string, min: number, max: number): number | null | undefined {
  const t = raw.trim().replace(/[_,\s]/g, '');
  if (t === '') return null;
  const n = Number(t);
  return Number.isFinite(n) && n >= min && n <= max ? n : undefined;
}

export function checkRows(
  rows: readonly RuleRow[],
): { ok: true; rules: NotifyRule[] } | { ok: false; errors: Map<RuleKind, RowErrors> } {
  const errors = new Map<RuleKind, RowErrors>();
  const rules = rows.map((row): NotifyRule => {
    const e: RowErrors = {};
    const minUsd = number(row.minUsd, 0, 1e12);
    if (minUsd === undefined) e.minUsd = 'Use a USD amount from 0, or leave empty for any size.';
    const coins = row.coins.split(/[\s,]+/).filter(Boolean);
    if (!coins.every(isCoin)) e.coins = 'List coins such as BTC, ETH; leave empty for every coin.';
    const distance = usesDistance(row.kind) ? number(row.distance, 0.1, 50) : null;
    if (distance === undefined) e.distance = 'Use a distance from 0.1 to 50 percent.';
    const cooldown = number(row.cooldown, 0, 86_400);
    if (cooldown === undefined || cooldown === null || !Number.isInteger(cooldown)) {
      e.cooldown = 'Use whole seconds from 0 to 86400.';
    }
    if (Object.keys(e).length > 0) errors.set(row.kind, e);
    return {
      kind: row.kind,
      enabled: row.enabled,
      min_usd: minUsd ?? null,
      coins: coins.map(normalizeCoin),
      max_distance_pct: distance ?? null,
      cooldown_secs: cooldown ?? 0,
      channels: CHANNELS.filter((c) => row.channels[c]),
    };
  });
  return errors.size > 0 ? { ok: false, errors } : { ok: true, rules };
}
