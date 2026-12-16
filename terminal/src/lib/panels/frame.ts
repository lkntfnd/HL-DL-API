import type { ApiError } from '../api/client';
import type { ResourceView } from '../data/resource.svelte';

export type BodyState =
  | { kind: 'ready' }
  | { kind: 'loading'; what: string }
  | { kind: 'empty'; message: string }
  | { kind: 'warming'; message: string }
  | { kind: 'no-symbol' }
  | { kind: 'error'; message: string; retry?: () => void };

export function errorMessage(error: ApiError): string {
  switch (error.kind) {
    case 'network':
      return 'The server could not be reached.';
    case 'timeout':
      return 'The server did not answer in time.';
    case 'http': {
      const wait =
        error.retryAfterMs !== null
          ? ` Retrying in ${Math.max(1, Math.ceil(error.retryAfterMs / 1000))} s.`
          : '';
      return `${error.message} (${error.code}).${wait}`;
    }
  }
}

export function resourceState<T>(
  view: ResourceView<T>,
  options: { what: string; isEmpty: (data: T) => boolean; empty: string },
): BodyState {
  if (view.data !== null) {
    return options.isEmpty(view.data)
      ? { kind: 'empty', message: options.empty }
      : { kind: 'ready' };
  }
  if (view.error !== null) {
    return { kind: 'error', message: errorMessage(view.error), retry: () => view.refresh() };
  }
  return { kind: 'loading', what: options.what };
}
