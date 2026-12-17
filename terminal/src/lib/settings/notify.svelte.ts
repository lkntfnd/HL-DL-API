import { explainNotifyError, getConfig, type NotifyConfig } from '../api/notify';

export type ConfigLoad =
  | { phase: 'loading' }
  | { phase: 'failed'; message: string }
  | { phase: 'ready'; config: NotifyConfig };

/** The outcome of one button press in a notification form. */
export type ActionState =
  | { phase: 'idle' }
  | { phase: 'busy'; what: string }
  | { phase: 'done'; message: string }
  | { phase: 'ask'; message: string }
  | { phase: 'failed'; message: string };

export const IDLE: ActionState = { phase: 'idle' };

class NotifySettings {
  load = $state.raw<ConfigLoad>({ phase: 'loading' });

  get config(): NotifyConfig | null {
    return this.load.phase === 'ready' ? this.load.config : null;
  }

  async refresh(): Promise<void> {
    if (this.load.phase !== 'ready') this.load = { phase: 'loading' };
    try {
      this.load = { phase: 'ready', config: await getConfig() };
    } catch (error) {
      this.load = { phase: 'failed', message: explainNotifyError(error) };
    }
  }

  accept(config: NotifyConfig): void {
    this.load = { phase: 'ready', config };
  }
}

export const notifySettings = new NotifySettings();

/** Runs a request for a form and turns its result or error into an ActionState. */
export async function attempt<T>(
  what: string,
  set: (state: ActionState) => void,
  run: () => Promise<T>,
  success: (result: T) => string,
  onError?: (error: unknown) => void,
): Promise<T | null> {
  set({ phase: 'busy', what });
  try {
    const result = await run();
    set({ phase: 'done', message: success(result) });
    return result;
  } catch (error) {
    set({ phase: 'failed', message: explainNotifyError(error) });
    onError?.(error);
    return null;
  }
}
