import { describe, expect, it } from 'vitest';
import { parseAccount, parseOrders } from './account';

describe('parseAccount', () => {
  it('reads the clearinghouse state strings into numbers', () => {
    const account = parseAccount({
      marginSummary: {
        accountValue: '32697.51',
        totalNtlPos: '11260.83',
        totalRawUsd: '28447.58',
        totalMarginUsed: '893.32',
      },
      withdrawable: '29157.25',
      assetPositions: [
        {
          type: 'oneWay',
          position: {
            coin: 'BTC',
            szi: '0.25',
            leverage: { type: 'cross', value: 40 },
            entryPx: '43740.8',
            positionValue: '12500',
            unrealizedPnl: '45.68',
            liquidationPx: '40000.0',
            marginUsed: '281.5',
          },
        },
        {
          type: 'oneWay',
          position: { coin: 'ETH', szi: '-2', positionValue: '8000', liquidationPx: null },
        },
        { type: 'oneWay', position: { coin: 'SOL', szi: '0' } },
        'garbage',
      ],
      time: 1765890000000,
    });
    expect(account.summary).toEqual({
      accountValue: 32697.51,
      marginUsed: 893.32,
      withdrawable: 29157.25,
      notional: 11260.83,
      leverage: 11260.83 / 32697.51,
    });
    expect(account.time).toBe(1765890000000);
    expect(account.positions).toEqual([
      {
        coin: 'BTC',
        side: 'long',
        size: 0.25,
        entry: 43740.8,
        mark: 50_000,
        value: 12_500,
        pnl: 45.68,
        leverage: 40,
        liq: 40_000,
        distance: 20,
        marginUsed: 281.5,
      },
      {
        coin: 'ETH',
        side: 'short',
        size: 2,
        entry: null,
        mark: 4_000,
        value: 8_000,
        pnl: null,
        leverage: null,
        liq: null,
        distance: null,
        marginUsed: null,
      },
    ]);
  });

  it('survives a body that is not an account', () => {
    expect(parseAccount(null)).toEqual({
      summary: {
        accountValue: null,
        marginUsed: null,
        withdrawable: null,
        notional: null,
        leverage: null,
      },
      positions: [],
      time: null,
    });
  });
});

describe('parseOrders', () => {
  it('maps sides and trigger orders, newest first, and drops malformed rows', () => {
    expect(
      parseOrders([
        {
          coin: 'BTC',
          limitPx: '99000.0',
          oid: 1,
          side: 'B',
          sz: '0.1',
          origSz: '0.3',
          timestamp: 5,
        },
        {
          coin: 'ETH',
          limitPx: '3900.0',
          oid: 2,
          side: 'A',
          sz: '1.0',
          timestamp: 9,
          isTrigger: true,
          triggerCondition: 'Price above 4000',
          reduceOnly: true,
          orderType: 'Stop Market',
        },
        { coin: 'ETH', oid: 3, side: 'X' },
      ]),
    ).toEqual([
      {
        oid: 2,
        coin: 'ETH',
        side: 'SELL',
        kind: 'Stop Market',
        price: 3900,
        size: 1,
        original: null,
        reduceOnly: true,
        trigger: 'Price above 4000',
        time: 9,
      },
      {
        oid: 1,
        coin: 'BTC',
        side: 'BUY',
        kind: 'Limit',
        price: 99000,
        size: 0.1,
        original: 0.3,
        reduceOnly: false,
        trigger: null,
        time: 5,
      },
    ]);
    expect(parseOrders({})).toEqual([]);
  });
});
