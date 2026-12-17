export type GateStatus =
  | { phase: 'idle' | 'connecting' }
  | { phase: 'open'; since: number; topics: readonly string[] }
  | { phase: 'waiting' | 'unauthorized' };

/**
 * Decides when a feed refills its history from the stream status: once when a stream that carries its
 * topics first opens, once after a failure, and once if the stream fails to come up at all. A reopen
 * with no failure in between is a topic change from another panel mounting; only the hand-over gap
 * was missed, and the periodic refresh covers that.
 */
export class BackfillGate {
  #openedAt: number | null = null;
  #broken = false;
  #filledOffline = false;

  constructor(private readonly topics: readonly (string | null)[]) {}

  shouldBackfill(s: GateStatus): boolean {
    if (s.phase === 'open') {
      if (
        s.since === this.#openedAt ||
        !this.topics.every((t) => t === null || s.topics.includes(t))
      )
        return false;
      const planned = this.#openedAt !== null && !this.#broken;
      this.#openedAt = s.since;
      this.#broken = false;
      return !planned;
    }
    if (s.phase === 'connecting') return false;
    this.#broken = true;
    if (s.phase === 'idle' || this.#filledOffline) return false;
    this.#filledOffline = true;
    return true;
  }
}
