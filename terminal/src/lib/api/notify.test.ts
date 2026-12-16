import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setApiKey } from './client';
import {
  discoverTelegram,
  explainNotifyError,
  getConfig,
  PATTERNS,
  saveDiscord,
  saveRules,
  saveTelegram,
  sendTest,
} from './notify';

const CONFIG = {
  editable: true,
  reason: null,
  telegram: { configured: true, bot_username: 'desk_bot', chat_id: '-1001', token_hint: 'x9Zq' },
  discord: { configured: false, mention_user_id: null, url_hint: null },
  rules: [
    {
      kind: 'liquidation',
      enabled: true,
      min_usd: 250000,
      coins: ['BTC'],
      max_distance_pct: null,
      cooldown_secs: 60,
      channels: ['telegram', 'pager'],
    },
    { kind: 'mystery', enabled: true },
  ],
};

interface Sent {
  url: string;
  method: string;
  headers: Record<string, string>;
  body: unknown;
}

let sent: Sent[] = [];

function serve(status: number, body: unknown) {
  vi.stubGlobal(
    'fetch',
    vi.fn(async (url: string, init: RequestInit) => {
      sent.push({
        url,
        method: init.method ?? 'GET',
        headers: init.headers as Record<string, string>,
        body: typeof init.body === 'string' ? JSON.parse(init.body) : undefined,
      });
      return new Response(JSON.stringify(body), {
        status,
        headers: { 'Content-Type': 'application/json' },
      });
    }),
  );
}

beforeEach(() => {
  sent = [];
  setApiKey('test-key');
});

afterEach(() => {
  vi.unstubAllGlobals();
  setApiKey(null);
});

describe('notify client', () => {
  it('reads the config with the session key and keeps only known kinds and channels', async () => {
    serve(200, CONFIG);
    const config = await getConfig();
    expect(sent[0]).toMatchObject({ url: '/api/notify/config', method: 'GET' });
    expect(sent[0]?.headers['X-API-Key']).toBe('test-key');
    expect(config.telegram).toEqual(CONFIG.telegram);
    expect(config.rules).toEqual([
      {
        kind: 'liquidation',
        enabled: true,
        min_usd: 250000,
        coins: ['BTC'],
        max_distance_pct: null,
        cooldown_secs: 60,
        channels: ['telegram'],
      },
    ]);
  });

  it('omits the bot token when only the chat changes', async () => {
    serve(200, CONFIG);
    await saveTelegram('-1001');
    await saveTelegram('42', '123456:abcdefghijklmnopqrstuvwxyzABCDEF1234');
    expect(sent.map((s) => [s.method, s.url, s.body])).toEqual([
      ['PUT', '/api/notify/telegram', { chat_id: '-1001' }],
      [
        'PUT',
        '/api/notify/telegram',
        { chat_id: '42', bot_token: '123456:abcdefghijklmnopqrstuvwxyzABCDEF1234' },
      ],
    ]);
    expect(sent[0]?.headers['Content-Type']).toBe('application/json');
  });

  it('sends a null mention to clear it and keeps the stored webhook when none is typed', async () => {
    serve(200, CONFIG);
    await saveDiscord(null);
    expect(sent[0]?.body).toEqual({ mention_user_id: null });
  });

  it('lists discovered chats, accepting numeric ids', async () => {
    serve(200, {
      bot_username: 'desk_bot',
      chats: [
        { id: 77, title: 'Me', type: 'private' },
        { id: '-1002', title: 'Desk', type: 'group' },
      ],
    });
    expect(await discoverTelegram('t')).toEqual({
      botUsername: 'desk_bot',
      chats: [
        { id: '77', title: 'Me', type: 'private' },
        { id: '-1002', title: 'Desk', type: 'group' },
      ],
    });
    expect(sent[0]).toMatchObject({ method: 'POST', body: { bot_token: 't' } });
  });

  it('puts rules and posts a test', async () => {
    serve(200, CONFIG);
    await saveRules([]);
    serve(200, { delivered: false, error: 'chat not found' });
    expect(await sendTest('discord')).toEqual({ delivered: false, error: 'chat not found' });
    expect(sent.map((s) => [s.method, s.url, s.body])).toEqual([
      ['PUT', '/api/notify/rules', { rules: [] }],
      ['POST', '/api/notify/test', { channel: 'discord' }],
    ]);
  });

  it.each([
    [
      403,
      { error: 'admin key required', code: 'admin_required' },
      'This key cannot change notifications. Only keys listed in HLDL_ADMIN_KEY_HASHES can.',
    ],
    [
      409,
      { error: 'no data dir', code: 'persistence_required' },
      'The server has no HLDL_DATA_DIR, so it cannot store notification settings.',
    ],
    [
      400,
      { error: 'chat_id is not a Telegram chat id', code: 'invalid_param' },
      'The server rejected the value: chat_id is not a Telegram chat id',
    ],
    [
      404,
      { error: 'not found', code: 'not_found' },
      'This server has no notification API. Update hldl-server to a version that has it.',
    ],
  ])('explains HTTP %i', async (status, body, message) => {
    serve(status, body);
    const error = await saveTelegram('1').catch((e: unknown) => e);
    expect(explainNotifyError(error)).toBe(message);
  });

  it('rejects a config without the editable flag', async () => {
    serve(200, { rules: [] });
    await expect(getConfig()).rejects.toThrow('unexpected notification config');
  });
});

describe('field patterns', () => {
  it.each([
    ['botToken', '123456789:AAEhBP0av28FzJx_abcdefghijklmnopq12', true],
    ['botToken', '123:short', false],
    ['chatId', '-1001234567890', true],
    ['chatId', '12a', false],
    ['webhookUrl', `https://discord.com/api/webhooks/123456789/${'a'.repeat(68)}`, true],
    ['webhookUrl', `https://evil.example/api/webhooks/123456789/${'a'.repeat(68)}`, false],
    ['mentionId', '123456789012345678', true],
    ['mentionId', '1234', false],
  ] as const)('%s %s is %s', (field, value, valid) => {
    expect(PATTERNS[field].test(value)).toBe(valid);
  });
});
