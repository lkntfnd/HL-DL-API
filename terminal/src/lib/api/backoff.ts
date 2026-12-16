export interface BackoffPolicy {
  baseMs: number;
  maxMs: number;
}

// Jitter spreads reconnects over [0.5, 1.0] of the step; Retry-After from the server is a floor.
export function backoffDelay(
  policy: BackoffPolicy,
  attempt: number,
  random: number,
  retryAfterMs: number | null = null,
): number {
  const step = Math.min(policy.maxMs, policy.baseMs * 2 ** Math.max(0, attempt));
  const jittered = Math.round(step * (0.5 + random / 2));
  return Math.max(jittered, retryAfterMs ?? 0);
}

export class RateMeter {
  #buckets: number[];
  #epoch = 0;

  constructor(readonly windowSecs = 5) {
    this.#buckets = new Array<number>(windowSecs).fill(0);
  }

  add(now: number, count = 1): void {
    this.#advance(now);
    const slot = Math.floor(now / 1000) % this.windowSecs;
    this.#buckets[slot] = (this.#buckets[slot] ?? 0) + count;
  }

  perSecond(now: number): number {
    this.#advance(now);
    const sum = this.#buckets.reduce((a, b) => a + b, 0);
    return sum / this.windowSecs;
  }

  #advance(now: number): void {
    const second = Math.floor(now / 1000);
    if (this.#epoch === 0) this.#epoch = second;
    const gap = Math.min(second - this.#epoch, this.windowSecs);
    for (let i = 1; i <= gap; i++) this.#buckets[(this.#epoch + i) % this.windowSecs] = 0;
    if (second > this.#epoch) this.#epoch = second;
  }
}
