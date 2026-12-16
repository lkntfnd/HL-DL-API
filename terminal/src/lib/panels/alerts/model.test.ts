import { describe, expect, it } from 'vitest';
import { channelList, cooldown, isDisabled, kindLabel, oneLine, redact } from './model';

describe('isDisabled', () => {
  it('is true only for an explicit enabled: false', () => {
    expect(isDisabled({ enabled: false })).toBe(true);
    expect(isDisabled({ enabled: true })).toBe(false);
    expect(isDisabled({})).toBe(false);
    expect(isDisabled(null)).toBe(false);
    expect(isDisabled(undefined)).toBe(false);
  });
});

describe('redact', () => {
  it('removes URLs and token-like strings', () => {
    expect(redact('see https://hooks.example.com/a/b?x=1 now')).toBe('see [link removed] now');
    expect(redact('go to www.example.com/x')).toBe('go to [link removed]');
    expect(redact('bot 123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw ok')).toBe(
      'bot [secret removed] ok',
    );
    expect(redact('key abcdefghijklmnopqrstuvwxyz0123456789ABCD')).toBe('key [secret removed]');
  });

  it('keeps wallets, hashes and ordinary text', () => {
    const wallet = '0xabcdef0123456789abcdef0123456789abcdef01';
    expect(redact(`0x…:ETH ${wallet}`)).toBe(`0x…:ETH ${wallet}`);
    expect(redact('Liquidation: BTC long $2,000,000')).toBe('Liquidation: BTC long $2,000,000');
  });
});

describe('oneLine', () => {
  it('joins message lines and redacts', () => {
    expect(oneLine('Liquidation: BTC long\nHyperliquid · 20 BTC\n\nrule: big https://x.io/y')).toBe(
      'Liquidation: BTC long | Hyperliquid · 20 BTC | rule: big [link removed]',
    );
  });
});

describe('labels', () => {
  it('formats kinds, cooldowns and channel lists', () => {
    expect(kindLabel('whale_trade')).toBe('WHALE TRADE');
    expect(cooldown(0)).toBe('NONE');
    expect(cooldown(45)).toBe('45s');
    expect(cooldown(60)).toBe('1m');
    expect(cooldown(90)).toBe('90s');
    expect(cooldown(7200)).toBe('2h');
    expect(channelList([])).toBe('--');
    expect(channelList(['tg-desk', 'discord-ops'])).toBe('tg-desk, discord-ops');
  });
});
