import { ApiError, isAbort } from '../../api/client';

export class OnDemand<T> {
  data = $state.raw<T | null>(null);
  error = $state.raw<ApiError | null>(null);
  loading = $state(false);
  fetchedAt = $state<number | null>(null);
  failedAt = $state<number | null>(null);

  #key: string | null = null;
  #controller: AbortController | null = null;

  get key(): string | null {
    return this.#key;
  }

  async load(key: string, fetcher: (signal: AbortSignal) => Promise<T>): Promise<void> {
    if (key !== this.#key) {
      this.#key = key;
      this.data = null;
      this.error = null;
      this.fetchedAt = null;
    }
    this.#controller?.abort();
    const controller = new AbortController();
    this.#controller = controller;
    this.loading = true;
    try {
      const data = await fetcher(controller.signal);
      if (controller.signal.aborted) return;
      this.data = data;
      this.error = null;
      this.fetchedAt = Date.now();
    } catch (e) {
      if (isAbort(e) || controller.signal.aborted) return;
      this.error =
        e instanceof ApiError
          ? e
          : new ApiError('http', 0, 'bad_response', 'The response could not be read.', null);
      this.failedAt = Date.now();
    } finally {
      if (this.#controller === controller) {
        this.#controller = null;
        this.loading = false;
      }
    }
  }

  reset(): void {
    this.abort();
    this.#key = null;
    this.data = null;
    this.error = null;
    this.fetchedAt = null;
  }

  abort(): void {
    this.#controller?.abort();
    this.#controller = null;
    this.loading = false;
  }
}
