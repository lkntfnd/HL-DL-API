import { describe, expect, it } from 'vitest';
import { SseParser, type SseMessage } from './sse';

const encoder = new TextEncoder();

const STREAM =
  '﻿: keep-alive\r\n' +
  'event: liquidation\r\n' +
  'data: {"coin":"BTC","notional":200000}\r\n' +
  '\r\n' +
  'event:mids\n' +
  'data:{"mids":\n' +
  'data: {"ETH":4000.1}}\n' +
  '\n' +
  'id: 7\r' +
  'event: poly_whale\r' +
  'data: {"market":"Will Ünïcødé €uro clear 1€?"}\r' +
  '\r' +
  'event: ignored-without-data\n' +
  '\n' +
  'retry: 2500\n' +
  'data\n' +
  '\n' +
  'event: lagged\r\n' +
  'data: {"skipped":12}\r\n' +
  '\r\n' +
  'event: truncated\n' +
  'data: never dispatched';

const EXPECTED: SseMessage[] = [
  { event: 'liquidation', data: '{"coin":"BTC","notional":200000}', id: null },
  { event: 'mids', data: '{"mids":\n{"ETH":4000.1}}', id: null },
  { event: 'poly_whale', data: '{"market":"Will Ünïcødé €uro clear 1€?"}', id: '7' },
  { event: 'message', data: '', id: '7' },
  { event: 'lagged', data: '{"skipped":12}', id: '7' },
];

function run(chunks: Uint8Array[]): { messages: SseMessage[]; retryMs: number | null } {
  const parser = new SseParser();
  const messages = chunks.flatMap((chunk) => parser.push(chunk));
  messages.push(...parser.end());
  return { messages, retryMs: parser.retryMs };
}

describe('SseParser', () => {
  const bytes = encoder.encode(STREAM);

  it('parses a whole stream in one chunk', () => {
    expect(run([bytes])).toEqual({ messages: EXPECTED, retryMs: 2500 });
  });

  it('gives the same messages for every two-chunk split', () => {
    for (let at = 0; at <= bytes.length; at++) {
      const result = run([bytes.slice(0, at), bytes.slice(at)]);
      expect(result.messages, `split at byte ${at}`).toEqual(EXPECTED);
    }
  });

  it('gives the same messages for every three-chunk split', () => {
    for (let a = 0; a <= bytes.length; a += 3) {
      for (let b = a; b <= bytes.length; b += 5) {
        const result = run([bytes.slice(0, a), bytes.slice(a, b), bytes.slice(b)]);
        expect(result.messages, `split at ${a} and ${b}`).toEqual(EXPECTED);
      }
    }
  });

  it('gives the same messages when fed one byte at a time', () => {
    const chunks = Array.from(bytes, (byte) => Uint8Array.of(byte));
    expect(run(chunks).messages).toEqual(EXPECTED);
  });

  it('treats CR LF split across chunks as one line break', () => {
    const parser = new SseParser();
    expect(parser.push(encoder.encode('data: a\r'))).toEqual([]);
    expect(parser.push(encoder.encode('\n\r'))).toEqual([
      { event: 'message', data: 'a', id: null },
    ]);
    expect(parser.push(encoder.encode('\ndata: b\n\n'))).toEqual([
      { event: 'message', data: 'b', id: null },
    ]);
  });
});
