import { ApiError, authHeaders, errorFromResponse, notifyUnauthorized } from './client';

export const RULE_KINDS = [
  'liquidation',
  'whale_trade',
  'position_change',
  'near_liquidation',
  'hlp_flip',
  'funding',
] as const;
export type RuleKind = (typeof RULE_KINDS)[number];

export const CHANNELS = ['telegram', 'discord'] as const;
export type Channel = (typeof CHANNELS)[number];

export interface NotifyRule {
  kind: RuleKind;
  enabled: boolean;
  min_usd: number | null;
  coins: string[];
  max_distance_pct: number | null;
  cooldown_secs: number;
  channels: Channel[];
}

export interface NotifyConfig {
  editable: boolean;
  reason: 'admin_required' | 'persistence_required' | null;
  telegram: {
    configured: boolean;
    bot_username: string | null;
    chat_id: string | null;
    token_hint: string | null;
  };
  discord: { configured: boolean; mention_user_id: string | null; url_hint: string | null };
  rules: NotifyRule[];
}

export interface TelegramChat {
  id: string;
  title: string;
  type: string;
}

export const PATTERNS = {
  botToken: /^\d{5,12}:[A-Za-z0-9_-]{30,64}$/,
  chatId: /^-?\d{1,20}$/,
  webhookUrl:
    /^https:\/\/(discord\.com|discordapp\.com)\/api\/webhooks\/\d{5,25}\/[A-Za-z0-9_-]{20,100}$/,
  mentionId: /^\d{15,22}$/,
} as const;

const isRecord = (v: unknown): v is Record<string, unknown> =>
  typeof v === 'object' && v !== null && !Array.isArray(v);
const str = (v: unknown): string | null => (typeof v === 'string' ? v : null);
const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);

function bad(what: string): never {
  throw new ApiError('http', 200, 'bad_response', `The server sent an unexpected ${what}.`, null);
}

function parseRule(raw: unknown): NotifyRule | null {
  if (!isRecord(raw)) return null;
  const kind = RULE_KINDS.find((k) => k === raw['kind']);
  if (!kind) return null;
  const coins = Array.isArray(raw['coins'])
    ? raw['coins'].filter((c): c is string => typeof c === 'string')
    : [];
  const channels = Array.isArray(raw['channels'])
    ? CHANNELS.filter((c) => (raw['channels'] as unknown[]).includes(c))
    : [];
  return {
    kind,
    enabled: raw['enabled'] === true,
    min_usd: num(raw['min_usd']),
    coins,
    max_distance_pct: num(raw['max_distance_pct']),
    cooldown_secs: num(raw['cooldown_secs']) ?? 0,
    channels,
  };
}

export function parseConfig(raw: unknown): NotifyConfig {
  if (!isRecord(raw) || typeof raw['editable'] !== 'boolean') bad('notification config');
  const tg = isRecord(raw['telegram']) ? raw['telegram'] : {};
  const dc = isRecord(raw['discord']) ? raw['discord'] : {};
  const reason = raw['reason'];
  return {
    editable: raw['editable'],
    reason: reason === 'admin_required' || reason === 'persistence_required' ? reason : null,
    telegram: {
      configured: tg['configured'] === true,
      bot_username: str(tg['bot_username']),
      chat_id: str(tg['chat_id']),
      token_hint: str(tg['token_hint']),
    },
    discord: {
      configured: dc['configured'] === true,
      mention_user_id: str(dc['mention_user_id']),
      url_hint: str(dc['url_hint']),
    },
    rules: (Array.isArray(raw['rules']) ? raw['rules'] : [])
      .map(parseRule)
      .filter((r): r is NotifyRule => r !== null),
  };
}

type Method = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';

export async function call(method: Method, path: string, body?: unknown): Promise<unknown> {
  const headers: Record<string, string> = { Accept: 'application/json', ...authHeaders() };
  if (body !== undefined) headers['Content-Type'] = 'application/json';
  let response: Response;
  try {
    response = await fetch(path, {
      method,
      headers,
      credentials: 'omit',
      signal: AbortSignal.timeout(20_000),
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    });
  } catch (e) {
    if (e instanceof DOMException && e.name === 'TimeoutError') {
      throw new ApiError('timeout', 0, 'timeout', 'The server did not answer in time.', null);
    }
    throw new ApiError('network', 0, 'network', 'The server could not be reached.', null);
  }
  if (!response.ok) {
    const error = await errorFromResponse(response);
    if (response.status === 401) notifyUnauthorized(error);
    throw error;
  }
  if (response.status === 204) return null;
  try {
    return await response.json();
  } catch {
    throw new ApiError('http', response.status, 'bad_response', 'The response was not JSON.', null);
  }
}

export const getConfig = async () => parseConfig(await call('GET', '/api/notify/config'));

export async function discoverTelegram(
  botToken: string,
): Promise<{ botUsername: string; chats: TelegramChat[] }> {
  const raw = await call('POST', '/api/notify/telegram/discover', { bot_token: botToken });
  if (!isRecord(raw) || typeof raw['bot_username'] !== 'string' || !Array.isArray(raw['chats'])) {
    bad('chat list');
  }
  const chats = raw['chats'].flatMap((c): TelegramChat[] => {
    if (!isRecord(c)) return [];
    const id = str(c['id']) ?? (num(c['id']) === null ? null : String(c['id']));
    return id === null ? [] : [{ id, title: str(c['title']) ?? id, type: str(c['type']) ?? '' }];
  });
  return { botUsername: raw['bot_username'], chats };
}

export const saveTelegram = async (chatId: string, botToken?: string) =>
  parseConfig(
    await call('PUT', '/api/notify/telegram', {
      chat_id: chatId,
      ...(botToken ? { bot_token: botToken } : {}),
    }),
  );

export const removeTelegram = async () => parseConfig(await call('DELETE', '/api/notify/telegram'));

export const saveDiscord = async (mentionUserId: string | null, webhookUrl?: string) =>
  parseConfig(
    await call('PUT', '/api/notify/discord', {
      mention_user_id: mentionUserId,
      ...(webhookUrl ? { webhook_url: webhookUrl } : {}),
    }),
  );

export const removeDiscord = async () => parseConfig(await call('DELETE', '/api/notify/discord'));

export const saveRules = async (rules: readonly NotifyRule[]) =>
  parseConfig(await call('PUT', '/api/notify/rules', { rules }));

export async function sendTest(
  channel: Channel,
): Promise<{ delivered: boolean; error: string | null }> {
  const raw = await call('POST', '/api/notify/test', { channel });
  if (!isRecord(raw) || typeof raw['delivered'] !== 'boolean') bad('test result');
  return { delivered: raw['delivered'], error: str(raw['error']) };
}

/** A sentence for the settings view; never repeats a secret because the server never echoes one. */
export function explainNotifyError(error: unknown): string {
  if (!(error instanceof ApiError)) return 'The request failed.';
  const wait =
    error.retryAfterMs !== null ? ` Try again in ${Math.ceil(error.retryAfterMs / 1000)} s.` : '';
  switch (error.code as string) {
    case 'admin_required':
      return 'This key cannot change notifications. Only keys listed in HLDL_ADMIN_KEY_HASHES can.';
    case 'persistence_required':
      return 'The server has no HLDL_DATA_DIR, so it cannot store notification settings.';
    case 'invalid_param':
      return error.message;
    case 'rate_limited':
      return `Too many changes in a short time.${wait}`;
    case 'network':
      return 'The server could not be reached.';
    case 'timeout':
      return 'The server did not answer in time.';
    default:
      return error.status === 404
        ? 'This server has no notification API. Update hldl-server to a version that has it.'
        : `The server answered HTTP ${error.status} (${error.code}): ${error.message}`;
  }
}
