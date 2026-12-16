import { describe, expect, it } from 'vitest';
import { feedStatuses, outageSummary, outageText } from './health';

const NOW = 1_000_000_000;
const LIMITS: Record<string, number> = {
  hyperliquid_whales: 300_000,
  hyperliquid_trades: 60_000,
  polymarket: 300_000,
};
const feed = (name: string, connected: boolean, last_message: number | null) => ({
  name,
  connected,
  last_message,
  messages: 0,
  reconnects: 0,
  errors: 0,
  silent_after_ms: LIMITS[name] ?? null,
  core: true,
});

describe('outageText', () => {
  it('names down and silent feeds separately', () => {
    const statuses = feedStatuses(
      [
        feed('binance_liquidations', false, null),
        feed('okx_liquidations', false, NOW - 5_000),
        feed('hyperliquid_whales', true, NOW - 400_000),
        feed('hyperliquid_trades', true, NOW - 1_000),
      ],
      NOW,
    );
    expect(outageText(statuses)).toBe('FEEDS DOWN BINANCE LIQ, OKX LIQ. SILENT HL WHALES');
    expect(outageSummary(statuses)).toBe('FEEDS 2 DOWN, 1 SILENT');
  });

  it('says nothing when every feed is healthy', () => {
    const statuses = feedStatuses([feed('bybit_liquidations', true, NOW - 9_000_000)], NOW);
    expect(statuses[0]?.state).toBe('ok');
    expect(outageText(statuses)).toBeNull();
    expect(outageSummary(statuses)).toBeNull();
  });
});
