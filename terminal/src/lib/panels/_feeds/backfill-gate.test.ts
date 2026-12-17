import { describe, expect, it } from 'vitest';
import { BackfillGate, type GateStatus } from './backfill-gate';

const open = (since: number, ...topics: string[]): GateStatus => ({ phase: 'open', since, topics });
const run = (gate: BackfillGate, steps: GateStatus[]) => steps.map((s) => gate.shouldBackfill(s));

describe('BackfillGate', () => {
  it('fetches once when the stream opens with the topics, and not again on a topic change', () => {
    const gate = new BackfillGate(['whales']);
    expect(
      run(gate, [
        open(1, 'mids'),
        { phase: 'connecting' },
        open(2, 'mids', 'whales'),
        { phase: 'connecting' },
        open(3, 'mids', 'positions', 'whales'),
      ]),
    ).toEqual([false, false, true, false, false]);
  });

  it('fetches once when the topics were already open on mount', () => {
    const gate = new BackfillGate(['whales']);
    expect(run(gate, [open(5, 'whales'), open(5, 'whales')])).toEqual([true, false]);
  });

  it('fetches again after a failure', () => {
    const gate = new BackfillGate(['whales']);
    expect(
      run(gate, [
        open(1, 'whales'),
        { phase: 'waiting' },
        { phase: 'connecting' },
        open(2, 'whales'),
      ]),
    ).toEqual([true, true, false, true]);
  });

  it('fetches once when the stream never comes up', () => {
    const gate = new BackfillGate(['whales']);
    expect(run(gate, [{ phase: 'idle' }, { phase: 'waiting' }, { phase: 'waiting' }])).toEqual([
      false,
      true,
      false,
    ]);
  });

  it('ignores topics null in the event table', () => {
    const gate = new BackfillGate([null]);
    expect(run(gate, [open(1)])).toEqual([true]);
  });
});
